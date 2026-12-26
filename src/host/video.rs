//! Lecteur vidéo et audio, exécuté dans le processus isolé.
//!
//! Media Foundation décode, joue le son et tient l'horloge. Chaque image est copiée à
//! la taille de l'écran dans la mémoire partagée. Voir `rquicklook::playback`.
use rquicklook::playback::{fit, Command, Update, SLOTS, SLOT_BYTES};
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{implement, Error, Interface, Ref, Result, BSTR, HRESULT};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Memory::{MapViewOfFile, FILE_MAP_WRITE};

/// Le fichier hérité, vu comme un flux COM en lecture seule.
#[implement(IStream)]
struct FileStream {
    file: Arc<File>,
    size: u64,
    at: AtomicU64,
}

impl ISequentialStream_Impl for FileStream_Impl {
    fn Read(&self, out: *mut core::ffi::c_void, length: u32, read: *mut u32) -> HRESULT {
        // SAFETY : COM garantit un tampon de `length` octets ; le compteur est facultatif.
        unsafe {
            let buffer = std::slice::from_raw_parts_mut(out.cast::<u8>(), length as usize);
            let at = self.at.load(Ordering::Relaxed);
            let result = self.file.seek_read(buffer, at);
            let count = *result.as_ref().unwrap_or(&0) as u32;
            self.at.store(at + u64::from(count), Ordering::Relaxed);
            if let Some(read) = read.as_mut() {
                *read = count;
            }
            match result {
                Err(_) => STG_E_READFAULT,
                Ok(_) if count < length => S_FALSE,
                Ok(_) => S_OK,
            }
        }
    }
    fn Write(&self, _: *const core::ffi::c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for FileStream_Impl {
    fn Seek(&self, by: i64, origin: STREAM_SEEK, out: *mut u64) -> Result<()> {
        let base = match origin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => self.at.load(Ordering::Relaxed),
            STREAM_SEEK_END => self.size,
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        let to = base.checked_add_signed(by).ok_or(STG_E_INVALIDFUNCTION)?;
        self.at.store(to, Ordering::Relaxed);
        // SAFETY : pointeur facultatif fourni par l'appelant COM.
        if let Some(out) = unsafe { out.as_mut() } {
            *out = to;
        }
        Ok(())
    }
    fn Stat(&self, out: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        // SAFETY : structure fournie par l'appelant COM.
        let out = unsafe { out.as_mut() }.ok_or(STG_E_INVALIDPOINTER)?;
        *out = STATSTG {
            r#type: STGTY_STREAM.0 as u32,
            cbSize: self.size,
            grfMode: STGM_READ,
            ..Default::default()
        };
        Ok(())
    }
    fn Clone(&self) -> Result<IStream> {
        Ok(FileStream {
            file: self.file.clone(),
            size: self.size,
            at: AtomicU64::new(self.at.load(Ordering::Relaxed)),
        }
        .into())
    }
    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }
    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }
}

#[derive(Default)]
struct Signals {
    /// Première image prête.
    ready: AtomicBool,
    /// Assez de données pour jouer : un son seul n'ira pas plus loin.
    playable: AtomicBool,
    failed: AtomicBool,
    /// Position ou état modifié : prévenir l'hôte sans attendre l'image suivante.
    changed: AtomicBool,
}

#[implement(IMFMediaEngineNotify)]
struct Notify(Arc<Signals>);

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, _: usize, _: u32) -> Result<()> {
        match MF_MEDIA_ENGINE_EVENT(event as i32) {
            MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY => self.0.ready.store(true, Ordering::Relaxed),
            MF_MEDIA_ENGINE_EVENT_CANPLAY => self.0.playable.store(true, Ordering::Relaxed),
            MF_MEDIA_ENGINE_EVENT_ERROR => self.0.failed.store(true, Ordering::Relaxed),
            MF_MEDIA_ENGINE_EVENT_PLAYING
            | MF_MEDIA_ENGINE_EVENT_PAUSE
            | MF_MEDIA_ENGINE_EVENT_ENDED
            | MF_MEDIA_ENGINE_EVENT_SEEKED => self.0.changed.store(true, Ordering::Relaxed),
            _ => {}
        }
        Ok(())
    }
}

struct Surface {
    size: (u32, u32),
    target: ID3D11Texture2D,
    staging: ID3D11Texture2D,
}

struct Screen {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    surface: Option<Surface>,
    /// Début de la mémoire partagée.
    memory: *mut u8,
}

impl Screen {
    unsafe fn new(memory: *mut u8) -> Result<Self> {
        let create = |driver, flags| {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | flags,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            Result::Ok((device.ok_or(E_FAIL)?, context.ok_or(E_FAIL)?))
        };
        // Sans carte graphique utilisable (machine virtuelle), Windows calcule lui-même.
        let (device, context): (ID3D11Device, ID3D11DeviceContext) =
            create(D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_VIDEO_SUPPORT)
                .or_else(|_| create(D3D_DRIVER_TYPE_WARP, Default::default()))?;
        let shared: ID3D11Multithread = device.cast()?;
        let _ = shared.SetMultithreadProtected(true);
        Ok(Self {
            device,
            context,
            surface: None,
            memory,
        })
    }

    unsafe fn resize(&mut self, size: (u32, u32)) -> Result<()> {
        if self.surface.as_ref().is_some_and(|s| s.size == size) {
            return Ok(());
        }
        let texture = |usage, bind: u32, access: u32| {
            let description = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: usage,
                BindFlags: bind,
                CPUAccessFlags: access,
                MiscFlags: 0,
            };
            let mut texture = None;
            self.device
                .CreateTexture2D(&description, None, Some(&mut texture))?;
            texture.ok_or(Error::from(E_FAIL))
        };
        self.surface = Some(Surface {
            size,
            target: texture(D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 as u32, 0)?,
            staging: texture(D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32)?,
        });
        Ok(())
    }

    /// Copie l'image courante du moteur dans un emplacement partagé.
    unsafe fn capture(
        &mut self,
        engine: &IMFMediaEngine,
        size: (u32, u32),
        slot: usize,
    ) -> Result<()> {
        self.resize(size)?;
        let surface = self.surface.as_ref().ok_or(E_FAIL)?;
        let whole = RECT {
            left: 0,
            top: 0,
            right: size.0 as i32,
            bottom: size.1 as i32,
        };
        let black = MFARGB {
            rgbAlpha: 255,
            ..Default::default()
        };
        engine.TransferVideoFrame(&surface.target, None, &whole, Some(&black))?;
        self.context.CopyResource(&surface.staging, &surface.target);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        self.context
            .Map(&surface.staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let stride = size.0 as usize * 4;
        // `fit` garantit stride × hauteur <= SLOT_BYTES.
        let to = self.memory.add(slot * SLOT_BYTES);
        for y in 0..size.1 as usize {
            let row = map.pData.cast::<u8>().add(y * map.RowPitch as usize);
            to.add(y * stride).copy_from_nonoverlapping(row, stride);
        }
        self.context.Unmap(&surface.staging, 0);
        Ok(())
    }
}

/// `args` : extension, plus grande dimension, mémoire partagée, tube de commandes.
pub fn main(args: &[&str]) -> i32 {
    let [extension, edge, memory, commands] = args else {
        return 2;
    };
    let (Ok(memory), Ok(commands), Ok(edge)) = (memory.parse(), commands.parse(), edge.parse())
    else {
        return 2;
    };
    // SAFETY : l'hôte vient de transmettre ces deux poignées à ce processus.
    match unsafe { run(extension, memory, commands, edge) } {
        Ok(()) => 0,
        Err(e) => e.code().0,
    }
}

/// Ouvre la mémoire partagée et écoute les commandes de l'hôte.
pub unsafe fn open_channel(memory: isize, commands: isize) -> Result<(*mut u8, Receiver<Command>)> {
    let view = MapViewOfFile(
        HANDLE(memory as *mut _),
        FILE_MAP_WRITE,
        0,
        0,
        SLOTS * SLOT_BYTES,
    );
    if view.Value.is_null() {
        return Err(windows::core::Error::from_thread());
    }
    let mut pipe = File::from(OwnedHandle::from_raw_handle(commands as *mut _));
    let (send, receive) = channel();
    std::thread::spawn(move || {
        while let Ok(command) = Command::read(&mut pipe) {
            if send.send(command).is_err() {
                break;
            }
        }
    });
    Ok((view.Value.cast(), receive))
}

unsafe fn run(extension: &str, memory: isize, commands: isize, edge: u32) -> Result<()> {
    CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    let (memory, receive) = open_channel(memory, commands)?;
    MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
    let screen = Screen::new(memory)?;
    let (mut token, mut manager) = (0, None);
    MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
    let manager = manager.ok_or(E_FAIL)?;
    manager.ResetDevice(&screen.device, token)?;

    let signals = Arc::new(Signals::default());
    let notify: IMFMediaEngineNotify = Notify(signals.clone()).into();
    let mut attributes = None;
    MFCreateAttributes(&mut attributes, 3)?;
    let attributes = attributes.ok_or(E_FAIL)?;
    attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
    attributes.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)?;
    attributes.SetUINT32(
        &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
        DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
    )?;
    let factory: IMFMediaEngineClassFactory =
        CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
    let engine = factory.CreateInstance(0, &attributes)?;

    let stdin = std::io::stdin().as_raw_handle();
    let file = File::from(OwnedHandle::from_raw_handle(stdin));
    let size = file.metadata().map_err(|_| STG_E_READFAULT)?.len();
    let stream: IStream = FileStream {
        file: Arc::new(file),
        size,
        at: AtomicU64::new(0),
    }
    .into();
    let bytes = MFCreateMFByteStreamOnStream(&stream)?;
    // L'adresse n'est jamais ouverte : son extension oriente seulement l'analyse.
    let hint = BSTR::from(format!("video.{extension}"));
    engine
        .cast::<IMFMediaEngineEx>()?
        .SetSourceFromByteStream(&bytes, &hint)?;
    let result = serve(&engine, screen, &signals, &receive, edge);
    let _ = engine.Shutdown();
    result
}

unsafe fn serve(
    engine: &IMFMediaEngine,
    mut screen: Screen,
    signals: &Signals,
    commands: &Receiver<Command>,
    edge: u32,
) -> Result<()> {
    let mut out = std::io::stdout().lock();
    let mut free = [true; SLOTS];
    let mut room = (edge, edge);
    // Une image attend d'être copiée.
    let mut pending = false;
    let mut started = false;
    let mut source = (0, 0);
    let mut shown_at = -1;
    let mut told = Instant::now();
    loop {
        let wait = if source == (0, 0) || engine.IsPaused().as_bool() && !pending {
            // Rien à montrer : réagir aux commandes suffit.
            15
        } else {
            4
        };
        let mut seek = None;
        let mut next = commands.recv_timeout(Duration::from_millis(wait));
        while let Ok(command) = next {
            match command {
                Command::Play => {
                    if engine.IsEnded().as_bool() {
                        engine.SetCurrentTime(0.0)?;
                    }
                    engine.Play()?;
                }
                Command::Pause => engine.Pause()?,
                Command::Seek(to) => {
                    // Pendant un glissement, seule la dernière position compte.
                    seek = Some(to.max(0.0));
                }
                Command::Volume(v) => engine.SetVolume(v.clamp(0.0, 1.0))?,
                Command::Rate(r) => {
                    let rate = r.clamp(0.25, 4.0);
                    // La valeur par défaut est reprise à chaque lecture.
                    engine.SetDefaultPlaybackRate(rate)?;
                    engine.SetPlaybackRate(rate)?;
                }
                Command::Size(w, h) => {
                    pending |= room != (w, h);
                    room = (w, h);
                }
                Command::Release(slot) => {
                    if let Some(slot) = free.get_mut(usize::from(slot)) {
                        *slot = true;
                    }
                }
            }
            next = commands.try_recv().map_err(|_| RecvTimeoutError::Timeout);
        }
        if let Some(to) = seek {
            let _ = engine.SetCurrentTime(to);
        }
        // L'hôte a fermé le tube : plus personne ne regarde.
        if next == Err(RecvTimeoutError::Disconnected) {
            return Ok(());
        }
        if signals.failed.load(Ordering::Relaxed) {
            return Err(engine
                .GetError()
                .and_then(|e| e.GetExtendedErrorCode())
                .err()
                .unwrap_or(E_FAIL.into()));
        }
        if !started {
            if signals.ready.load(Ordering::Relaxed) && engine.HasVideo().as_bool() {
                engine.GetNativeVideoSize(Some(&mut source.0), Some(&mut source.1))?;
            } else if !signals.playable.load(Ordering::Relaxed) || engine.HasVideo().as_bool() {
                continue;
            } else if !engine.HasAudio().as_bool() {
                return Err(MF_E_INVALIDMEDIATYPE.into());
            }
            started = true;
            pending = true;
            signals.changed.store(true, Ordering::Relaxed);
        }
        let sound = source == (0, 0);
        pending &= !sound;
        // Sans image nouvelle, l'appel réussit aussi et répète la même date.
        if let Some(time) = engine.OnVideoStreamTick().ok().filter(|_| !sound) {
            pending |= time != shown_at;
            shown_at = time;
        }
        let size = fit(source, (room.0.min(source.0), room.1.min(source.1)));
        let slot = free.iter().position(|f| *f).filter(|_| pending);
        if let Some(slot) = slot {
            screen.capture(engine, size, slot)?;
            free[slot] = false;
            pending = false;
        }
        let changed = signals.changed.swap(false, Ordering::Relaxed);
        if slot.is_none() && !changed && told.elapsed() < Duration::from_millis(250) {
            continue;
        }
        told = Instant::now();
        let update = Update {
            slot: slot.map(|s| s as u8),
            size,
            source,
            position: engine.GetCurrentTime(),
            duration: engine.GetDuration(),
            paused: engine.IsPaused().as_bool(),
            ended: engine.IsEnded().as_bool(),
            audio: engine.HasAudio().as_bool(),
        };
        if update
            .write(&mut out)
            .and_then(|()| std::io::Write::flush(&mut out))
            .is_err()
        {
            return Ok(());
        }
    }
}
