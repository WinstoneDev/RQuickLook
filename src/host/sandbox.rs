//! Lance le processus de décodage avec le strict nécessaire et surveille sa réponse.
use crate::worker::Job;
use rquicklook::preview::{Bitmap, PreviewError, Request};
use rquicklook::provider::{Budget, CancelToken, DecodeMode, Decoder, Source};
use rquicklook::wire;
use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::core::{Error, Owned, Result, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::SystemServices::SE_GROUP_INTEGRITY;
use windows::Win32::System::Threading::*;

/// Mémoire maximale du processus de décodage.
const MEMORY_LIMIT: usize = 768 * 1024 * 1024;

pub struct Sandbox;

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
        Child::start(&job.to_args(), &source.file)
            .map_err(|e| PreviewError::Other(format!("Décodage isolé indisponible : {e}")))?
            .wait(budget, cancel)
    }
}

/// Processus confiné ; le détruire l'arrête.
pub struct Child {
    pub output: Option<File>,
    _process: Owned<HANDLE>,
    _job: Owned<HANDLE>,
}

impl Child {
    /// Attend la réponse. Dans tous les cas, fermer le job tue ensuite le processus.
    pub fn wait(
        mut self,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> std::result::Result<Bitmap, PreviewError> {
        let (send, receive) = mpsc::channel();
        let max_pixels = budget.output_pixels;
        if let Some(mut output) = self.output.take() {
            std::thread::spawn(move || {
                let _ = send.send(wire::read(&mut output, max_pixels));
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

    pub fn start(args: &[String], input: &File) -> Result<Self> {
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
            let job = limited_job()?;
            let token = low_token()?;
            let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
            CreatePipe(&mut read, &mut write, None, 0)?;
            let output = File::from(OwnedHandle::from_raw_handle(read.0));
            let write = Owned::new(write);
            let stdin = inheritable(HANDLE(input.as_raw_handle()))?;
            let stdout = inheritable(*write)?;

            let handles = [*stdin, *stdout];
            let jobs = [*job];
            let attributes = Attributes::new(&handles, &jobs)?;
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
unsafe fn limited_job() -> Result<Owned<HANDLE>> {
    let job = Owned::new(CreateJobObjectW(None, None)?);
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    limits.ProcessMemoryLimit = MEMORY_LIMIT;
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

/// Liste d'attributs : seules deux poignées sont héritées, et le processus naît
/// déjà dans son job.
struct Attributes(Vec<usize>);

impl Attributes {
    /// Les tranches doivent survivre à la création du processus.
    unsafe fn new(handles: &[HANDLE], jobs: &[HANDLE]) -> Result<Self> {
        let mut size = 0;
        // Le premier appel échoue toujours : il ne renvoie que la taille.
        let _ = InitializeProcThreadAttributeList(None, 2, None, &mut size);
        let mut buffer = Self(vec![0usize; size.div_ceil(size_of::<usize>())]);
        InitializeProcThreadAttributeList(
            Some(LPPROC_THREAD_ATTRIBUTE_LIST(buffer.0.as_mut_ptr().cast())),
            2,
            None,
            &mut size,
        )?;
        for (attribute, values) in [
            (PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles),
            (PROC_THREAD_ATTRIBUTE_JOB_LIST, jobs),
        ] {
            UpdateProcThreadAttribute(
                buffer.list(),
                0,
                attribute as usize,
                Some(values.as_ptr().cast()),
                size_of_val(values),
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

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY : la liste a été initialisée par `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) }
    }
}
