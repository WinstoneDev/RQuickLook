//! Lance le processus de décodage avec le strict nécessaire et surveille sa réponse.
use crate::player::Player;
use crate::worker::Job;
use rquicklook::lang::tr;
use rquicklook::page::{self, Word};
use rquicklook::preview::{Bitmap, PreviewError, Request};
use rquicklook::provider::{Budget, CancelToken, DecodeMode, Decoder, Source};
use rquicklook::selection::Generation;
use rquicklook::wire;
use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{w, Error, Owned, Result, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Isolation::*;
use windows::Win32::Security::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::SystemServices::SE_GROUP_INTEGRITY;
use windows::Win32::System::Threading::*;

/// Mémoire maximale du processus de décodage.
const MEMORY_LIMIT: usize = 768 * 1024 * 1024;
/// Le lecteur garde plusieurs images décodées : 1,1 Gio mesurés en 4500 × 3000.
const PLAYER_MEMORY_LIMIT: usize = 2048 * 1024 * 1024;

/// Lecteurs prêts, en attente que l'interface les prenne.
type Stage = Mutex<Vec<(Generation, Player)>>;

#[derive(Default)]
pub struct Sandbox {
    stage: Stage,
}

impl Sandbox {
    /// Remet le lecteur préparé pour cette demande et arrête les plus anciens.
    pub fn take(&self, generation: Generation) -> Option<Player> {
        let mut stage = self.stage.lock().unwrap_or_else(PoisonError::into_inner);
        let at = stage.iter().position(|(g, _)| *g == generation);
        let found = at.map(|i| stage.swap_remove(i).1);
        stage.retain(|(g, _)| *g > generation);
        found
    }

    fn keep(&self, generation: Generation, player: Player) {
        let mut stage = self.stage.lock().unwrap_or_else(PoisonError::into_inner);
        stage.push((generation, player));
    }
}

impl Decoder for Sandbox {
    fn decode(
        &self,
        mode: DecodeMode,
        source: &Source,
        request: &Request,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> std::result::Result<Bitmap, PreviewError> {
        (&source.file).seek(SeekFrom::Start(0))?;
        let job = Job {
            mode,
            page: request.page,
            max_edge: request.max_edge,
            source_pixels: budget.source_pixels,
            output_pixels: budget.output_pixels,
            path: match mode {
                // Seules les vignettes passent par le Shell, qui exige un chemin.
                DecodeMode::Thumbnail => source.path.to_string_lossy().into_owned(),
                _ => "-".into(),
            },
        };
        cancel.check()?;
        // Les extensions de vignettes ouvrent elles-mêmes le fichier par son chemin.
        let walls = match mode {
            DecodeMode::Thumbnail => Walls::LowIntegrity,
            _ => Walls::Container,
        };
        let args = job.to_args();
        Child::start(&args, &source.file, walls)
            // Conteneur refusé par la machine (partage réseau, stratégie) : garder au moins
            // l'intégrité basse. Le contenu du fichier ne peut pas provoquer ce repli.
            .or_else(|_| Child::start(&args, &source.file, Walls::LowIntegrity))
            .map_err(|e| {
                PreviewError::Other(format!(
                    "{}{e}",
                    tr(
                        "Décodage isolé indisponible : ",
                        "Isolated decoding unavailable: "
                    )
                ))
            })?
            .wait(budget, cancel)
    }

    fn animate(
        &self,
        source: &Source,
        request: &Request,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> bool {
        // Réglage « Effets d'animation » de Windows.
        if !crate::window::animations_wanted() || (&source.file).seek(SeekFrom::Start(0)).is_err() {
            return false;
        }
        let wake = crate::window::wake_media;
        let job = Playing::Animation;
        match Player::open(job, &source.file, budget, cancel, wake) {
            Ok(player) => {
                self.keep(request.generation, player);
                true
            }
            Err(_) => false,
        }
    }

    fn words(
        &self,
        source: &Source,
        request: &Request,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> std::result::Result<Vec<Word>, PreviewError> {
        (&source.file).seek(SeekFrom::Start(0))?;
        let args = ["words".to_string(), request.page.to_string()];
        Child::start(&args, &source.file, Walls::Container)
            .map_err(|e| PreviewError::Other(e.message()))?
            .wait_for(budget, cancel, page::read)
    }

    fn play(
        &self,
        extension: &str,
        source: &Source,
        request: &Request,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> std::result::Result<Option<(u32, u32)>, PreviewError> {
        let wake = crate::window::wake_media;
        let job = Playing::Media {
            extension,
            edge: request.max_edge,
        };
        let player = Player::open(job, &source.file, budget, cancel, wake)?;
        let size = player.state().source;
        self.keep(request.generation, player);
        Ok((size != (0, 0)).then_some(size))
    }
}

/// Travail confié à un processus qui dure autant que l'aperçu.
#[derive(Clone, Copy)]
pub enum Playing<'a> {
    Media { extension: &'a str, edge: u32 },
    Animation,
}

/// Étanchéité du processus, en plus du job et de l'intégrité basse.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Walls {
    /// Ni fichiers de l'utilisateur, ni réseau : seules les poignées reçues sont lisibles.
    Container,
    /// Lecture permise, écriture refusée.
    LowIntegrity,
}

/// Processus confiné ; le détruire l'arrête.
pub struct Child {
    pub output: Option<File>,
    _process: Owned<HANDLE>,
    _job: Owned<HANDLE>,
}

// SAFETY : ces poignées valent pour tout le processus et n'ont qu'un propriétaire.
unsafe impl Send for Child {}

impl Child {
    /// Attend la réponse. Dans tous les cas, fermer le job tue ensuite le processus.
    pub fn wait(
        self,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> std::result::Result<Bitmap, PreviewError> {
        let max_pixels = budget.output_pixels;
        self.wait_for(budget, cancel, move |output| wire::read(output, max_pixels))
    }

    fn wait_for<T: Send + 'static>(
        mut self,
        budget: &Budget,
        cancel: &CancelToken,
        read: impl FnOnce(&mut File) -> std::result::Result<T, PreviewError> + Send + 'static,
    ) -> std::result::Result<T, PreviewError> {
        let (send, receive) = mpsc::channel();
        if let Some(mut output) = self.output.take() {
            std::thread::spawn(move || {
                let _ = send.send(read(&mut output));
            });
        }
        let deadline = Instant::now() + budget.time;
        loop {
            // La réponse réveille immédiatement ; l'intervalle ne borne que l'annulation.
            match receive.recv_timeout(Duration::from_millis(15)) {
                Ok(result) => return result,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(PreviewError::Corrupt(String::new()))
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            cancel.check()?;
            if Instant::now() > deadline {
                return Err(PreviewError::LimitReached);
            }
        }
    }

    pub fn start(args: &[String], input: &File, walls: Walls) -> Result<Self> {
        Self::start_with(args, input, walls, &[])
    }

    /// Lecteur, toujours dans le conteneur. Renvoie aussi le tube de commandes.
    pub fn start_player(job: Playing, input: &File, memory: HANDLE) -> Result<(Self, File)> {
        // SAFETY : poignées neuves, confiées à leurs propriétaires.
        unsafe {
            let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
            CreatePipe(&mut read, &mut write, None, 0)?;
            let (read, write) = (Owned::new(read), OwnedHandle::from_raw_handle(write.0));
            let (read, memory) = (inheritable(*read)?, inheritable(memory)?);
            let channel = [
                (memory.0 as isize).to_string(),
                (read.0 as isize).to_string(),
            ];
            let mut args = match job {
                Playing::Media { extension, edge } => {
                    vec!["play".to_string(), extension.into(), edge.to_string()]
                }
                Playing::Animation => vec!["animate".to_string()],
            };
            args.extend(channel);
            let extra = [*memory, *read];
            let child = Self::start_with(&args, input, Walls::Container, &extra)?;
            Ok((child, write.into()))
        }
    }

    fn start_with(args: &[String], input: &File, walls: Walls, extra: &[HANDLE]) -> Result<Self> {
        match Self::launch(args, input, walls, extra) {
            // Premier décodage : Windows ne trouve pas encore le conteneur.
            Err(e)
                if walls == Walls::Container && e.code() == ERROR_FILE_NOT_FOUND.to_hresult() =>
            {
                create_profile()?;
                Self::launch(args, input, walls, extra)
            }
            result => result,
        }
    }

    fn launch(args: &[String], input: &File, walls: Walls, extra: &[HANDLE]) -> Result<Self> {
        let program = std::env::current_exe().map_err(|_| Error::from(ERROR_FILE_NOT_FOUND))?;
        let mut command: Vec<u16> = format!("\"{}\" --worker", program.display())
            .encode_utf16()
            .collect();
        for arg in args {
            // Un chemin Windows ne contient jamais de guillemet ; tout autre cas est refusé.
            if arg.contains('"') || arg.ends_with('\\') {
                return Err(ERROR_INVALID_PARAMETER.into());
            }
            command.extend(format!(" \"{arg}\"").encode_utf16());
        }
        command.push(0);
        let program: Vec<u16> = program
            .to_string_lossy()
            .encode_utf16()
            .chain([0])
            .collect();

        // SAFETY : toutes les structures pointées vivent jusqu'à la fin de l'appel,
        // et chaque poignée créée est confiée à un propriétaire.
        unsafe {
            // Seul le lecteur reçoit des poignées supplémentaires.
            let job = limited_job(if extra.is_empty() {
                MEMORY_LIMIT
            } else {
                PLAYER_MEMORY_LIMIT
            })?;
            let token = low_token()?;
            let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
            CreatePipe(&mut read, &mut write, None, 0)?;
            let output = File::from(OwnedHandle::from_raw_handle(read.0));
            let write = Owned::new(write);
            let stdin = inheritable(HANDLE(input.as_raw_handle()))?;
            let stdout = inheritable(*write)?;

            let handles = [&[*stdin, *stdout], extra].concat();
            let jobs = [*job];
            let container = match walls {
                Walls::Container => Some(Container::new()?),
                Walls::LowIntegrity => None,
            };
            let capabilities: Vec<_> = container.iter().map(Container::capabilities).collect();
            let attributes = Attributes::new(&handles, &jobs, &capabilities)?;
            let startup = STARTUPINFOEXW {
                StartupInfo: STARTUPINFOW {
                    cb: size_of::<STARTUPINFOEXW>() as u32,
                    dwFlags: STARTF_USESTDHANDLES,
                    hStdInput: *stdin,
                    hStdOutput: *stdout,
                    ..Default::default()
                },
                lpAttributeList: attributes.list(),
            };
            let mut info = PROCESS_INFORMATION::default();
            CreateProcessAsUserW(
                Some(*token),
                PCWSTR(program.as_ptr()),
                Some(PWSTR(command.as_mut_ptr())),
                None,
                None,
                true,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
                None,
                None,
                &startup.StartupInfo,
                &mut info,
            )?;
            let _ = CloseHandle(info.hThread);
            Ok(Self {
                output: Some(output),
                _process: Owned::new(info.hProcess),
                _job: job,
            })
        }
    }
}

unsafe fn inheritable(handle: HANDLE) -> Result<Owned<HANDLE>> {
    let mut copy = HANDLE::default();
    let process = GetCurrentProcess();
    DuplicateHandle(
        process,
        handle,
        process,
        &mut copy,
        0,
        true,
        DUPLICATE_SAME_ACCESS,
    )?;
    Ok(Owned::new(copy))
}

/// Un seul processus, mémoire bornée, aucun accès aux fenêtres ni au presse-papiers.
unsafe fn limited_job(memory: usize) -> Result<Owned<HANDLE>> {
    let job = Owned::new(CreateJobObjectW(None, None)?);
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    limits.ProcessMemoryLimit = memory;
    SetInformationJobObject(
        *job,
        JobObjectExtendedLimitInformation,
        (&raw const limits).cast(),
        size_of_val(&limits) as u32,
    )?;
    let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_HANDLES
            | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS
            | JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_EXITWINDOWS,
    };
    SetInformationJobObject(
        *job,
        JobObjectBasicUIRestrictions,
        (&raw const ui).cast(),
        size_of_val(&ui) as u32,
    )?;
    Ok(job)
}

/// Copie de notre jeton, sans privilège et à basse intégrité : le processus ne
/// peut pas écrire dans les dossiers ni les clés de l'utilisateur.
unsafe fn low_token() -> Result<Owned<HANDLE>> {
    let mut current = HANDLE::default();
    OpenProcessToken(
        GetCurrentProcess(),
        TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT,
        &mut current,
    )?;
    let current = Owned::new(current);
    let mut restricted = HANDLE::default();
    CreateRestrictedToken(
        *current,
        DISABLE_MAX_PRIVILEGE,
        None,
        None,
        None,
        &mut restricted,
    )?;
    let restricted = Owned::new(restricted);
    let mut sid = [0u8; SECURITY_MAX_SID_SIZE as usize];
    let mut length = sid.len() as u32;
    let sid = PSID(sid.as_mut_ptr().cast());
    CreateWellKnownSid(WinLowLabelSid, None, Some(sid), &mut length)?;
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: sid,
            Attributes: SE_GROUP_INTEGRITY as u32,
        },
    };
    SetTokenInformation(
        *restricted,
        TokenIntegrityLevel,
        (&raw const label).cast(),
        size_of_val(&label) as u32 + length,
    )?;
    Ok(restricted)
}

const PROFILE: PCWSTR = w!("RQuickLook.Decoder");

/// Identité AppContainer sans aucune capacité.
struct Container(PSID);

impl Container {
    unsafe fn new() -> Result<Self> {
        DeriveAppContainerSidFromAppContainerName(PROFILE).map(Self)
    }

    fn capabilities(&self) -> SECURITY_CAPABILITIES {
        SECURITY_CAPABILITIES {
            AppContainerSid: self.0,
            ..Default::default()
        }
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        // SAFETY : SID alloué par DeriveAppContainerSidFromAppContainerName.
        unsafe { FreeSid(self.0) };
    }
}

/// Enregistre le conteneur pour l'utilisateur courant. Il ne contient aucune donnée :
/// absent ou supprimé, il est simplement recréé.
fn create_profile() -> Result<()> {
    // SAFETY : chaînes constantes ; le SID reçu est libéré aussitôt.
    unsafe {
        let text = w!("Décodage isolé de RQuickLook");
        match CreateAppContainerProfile(PROFILE, w!("RQuickLook"), text, None) {
            Ok(sid) => {
                FreeSid(sid);
                Ok(())
            }
            // Deux décodages simultanés : l'autre vient de le créer.
            Err(e) if e.code() == ERROR_ALREADY_EXISTS.to_hresult() => Ok(()),
            Err(e) => Err(e),
        }
    }
}

/// Supprime le conteneur à la désinstallation ; réussit aussi s'il n'existe pas.
pub fn remove_profile() -> Result<()> {
    // SAFETY : chaîne constante.
    unsafe { DeleteAppContainerProfile(PROFILE) }
}

/// Liste d'attributs : seules deux poignées sont héritées, et le processus naît
/// déjà dans son job et son conteneur.
struct Attributes(Vec<usize>);

impl Attributes {
    /// Les tranches doivent survivre à la création du processus.
    unsafe fn new(
        handles: &[HANDLE],
        jobs: &[HANDLE],
        capabilities: &[SECURITY_CAPABILITIES],
    ) -> Result<Self> {
        let mut size = 0;
        // Le premier appel échoue toujours : il ne renvoie que la taille.
        let _ = InitializeProcThreadAttributeList(None, 3, None, &mut size);
        let mut buffer = Self(vec![0usize; size.div_ceil(size_of::<usize>())]);
        InitializeProcThreadAttributeList(
            Some(LPPROC_THREAD_ATTRIBUTE_LIST(buffer.0.as_mut_ptr().cast())),
            3,
            None,
            &mut size,
        )?;
        for (attribute, values) in [
            (PROC_THREAD_ATTRIBUTE_HANDLE_LIST, bytes(handles)),
            (PROC_THREAD_ATTRIBUTE_JOB_LIST, bytes(jobs)),
            (
                PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
                bytes(capabilities),
            ),
        ] {
            if values.1 == 0 {
                continue;
            }
            UpdateProcThreadAttribute(
                buffer.list(),
                0,
                attribute as usize,
                Some(values.0),
                values.1,
                None,
                None,
            )?;
        }
        Ok(buffer)
    }

    fn list(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.0.as_ptr().cast_mut().cast())
    }
}

fn bytes<T>(values: &[T]) -> (*const core::ffi::c_void, usize) {
    (values.as_ptr().cast(), size_of_val(values))
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY : la liste a été initialisée par `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) }
    }
}
