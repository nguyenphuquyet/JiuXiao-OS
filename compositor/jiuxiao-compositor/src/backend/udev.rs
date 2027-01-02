//! Session, udev, libinput and DRM event wiring for the standalone backend.
//!
//! `libseat` grants access to `/dev/dri/card*` and `/dev/input/*` from a TTY or
//! a display manager without running the compositor as root. udev reports DRM
//! hotplug, libinput delivers keyboard/pointer events, and VBlank events from
//! each `DrmDeviceNotifier` pace frame submission.

use std::{
    collections::HashMap, error::Error, os::unix::fs::MetadataExt, path::PathBuf, time::Duration,
};

use smithay::{
    backend::{
        libinput::LibinputSessionInterface,
        session::{libseat::LibSeatSession, Event as SessionEvent, Session},
        udev::{primary_gpu, UdevBackend, UdevEvent},
    },
    reexports::{
        calloop::{
            timer::{TimeoutAction, Timer},
            EventLoop,
        },
        input::Libinput,
    },
};
use tracing::{error, info};

use crate::{
    backend::{drm::DrmState, idle_interval, input, periodic_tick, Backend},
    CalloopData,
};

pub fn init(
    event_loop: &mut EventLoop<CalloopData>,
    data: &mut CalloopData,
) -> Result<(), Box<dyn Error>> {
    // A logind/seatd session is required for DRM master and libinput device
    // access. On a plain TTY this is normally granted by logind to the active
    // seat; `seatd` is the alternative on systems without logind.
    let (session, session_notifier) = LibSeatSession::new().map_err(|error| {
        format!(
            "could not acquire a libseat session ({error}); run from an active TTY/display-manager session with seatd or logind"
        )
    })?;
    let seat_name = session.seat();
    let udev = UdevBackend::new(&seat_name)?;

    let devices: Vec<(u64, PathBuf)> = udev
        .device_list()
        .map(|(device_id, path)| (device_id as u64, path.to_path_buf()))
        .collect();
    let primary_path = primary_gpu(&seat_name).ok().flatten();
    let preferred = primary_path
        .as_ref()
        .and_then(|path| std::fs::metadata(path).ok())
        .map(|metadata| metadata.rdev());

    let mut libinput_context =
        Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.clone().into());
    libinput_context
        .udev_assign_seat(&seat_name)
        .map_err(|error| format!("libinput could not assign {seat_name}: {error:?}"))?;

    let device_map: HashMap<u64, PathBuf> = devices.iter().cloned().collect();
    data.backend = Some(Backend::Drm(DrmState::new(session, device_map, preferred)));

    // Initialize the primary GPU before any other device so the first frame
    // is presented as soon as the loop starts. Fall back to any DRM device if
    // udev/logind did not report a primary one.
    let initial = preferred
        .and_then(|id| {
            devices
                .iter()
                .find(|(device_id, _)| *device_id == id)
                .cloned()
        })
        .or_else(|| devices.first().cloned());
    if let Some((device_id, path)) = initial {
        let CalloopData { state, backend, .. } = data;
        if let Some(Backend::Drm(drm)) = backend.as_mut() {
            drm.on_udev_added(state, device_id, &path);
            // The primary device may fail the GPU check; try the others.
            for (device_id, path) in &devices {
                if drm.has_gpu() {
                    break;
                }
                drm.on_udev_added(state, *device_id, path);
            }
            if !drm.has_gpu() {
                return Err(format!(
                    "no DRM device could be used for rendering: {}",
                    drm.last_error().unwrap_or("unknown error")
                )
                .into());
            }
        }
    }

    input::install(event_loop, libinput_context.clone())?;

    // VT switching: release DRM master and suspend libinput before another
    // session takes over; re-acquire and repaint when this VT becomes active.
    event_loop.handle().insert_source(
        session_notifier,
        move |event, _, data: &mut CalloopData| match event {
            SessionEvent::PauseSession => {
                libinput_context.suspend();
                if let Some(Backend::Drm(drm)) = data.backend.as_mut() {
                    drm.pause();
                }
                info!("libseat session paused; DRM master released");
            }
            SessionEvent::ActivateSession => {
                if let Err(error) = libinput_context.resume() {
                    error!(?error, "could not resume libinput");
                }
                if let Some(Backend::Drm(drm)) = data.backend.as_mut() {
                    drm.resume();
                }
                info!("libseat session active; DRM master re-acquired");
            }
        },
    )?;

    event_loop
        .handle()
        .insert_source(udev, |event, _, data: &mut CalloopData| {
            let CalloopData { state, backend, .. } = data;
            let Some(Backend::Drm(drm)) = backend.as_mut() else {
                return;
            };
            match event {
                UdevEvent::Added { device_id, path } => {
                    drm.on_udev_added(state, device_id as u64, &path);
                }
                UdevEvent::Changed { device_id } => {
                    drm.on_udev_changed(state, device_id as u64);
                }
                UdevEvent::Removed { device_id } => {
                    drm.on_udev_removed(state, device_id as u64);
                }
            }
        })?;

    // Clock, configuration, IME reload and window-preview grace-period work.
    let idle_timer = Timer::from_duration(Duration::from_millis(100));
    event_loop.handle().insert_source(
        idle_timer,
        |_deadline, _metadata: &mut (), data: &mut CalloopData| {
            periodic_tick(data);
            TimeoutAction::ToDuration(idle_interval(data))
        },
    )?;

    // Presentation tick. It only builds a scene when the shared state asked
    // for a redraw; a static desktop does no rendering and no UI re-upload.
    // VBlank pacing is enforced by `ActiveOutput::awaiting_vblank`, so a
    // pending dirty flag waits for the previous frame to be scanned out.
    // `poll_vblank_timeout` is the ~16.6 ms fallback timer for virtual drivers
    // (simpledrm/bochs/cirrus) that never deliver a VBlank event.
    let frame_timer = Timer::from_duration(Duration::from_millis(16));
    event_loop.handle().insert_source(
        frame_timer,
        |_deadline, _metadata: &mut (), data: &mut CalloopData| {
            let CalloopData { state, backend, .. } = data;
            if let Some(Backend::Drm(drm)) = backend.as_mut() {
                drm.poll_vblank_timeout();
                if drm.take_redraw() {
                    drm.render(state);
                }
            }
            TimeoutAction::ToDuration(Duration::from_millis(16))
        },
    )?;

    data.state.inhibit_logind_power_key();

    info!(
        socket = %data.state.socket_name.to_string_lossy(),
        seat = %seat_name,
        backend = "drm",
        "JiuXiao compositor is ready"
    );
    Ok(())
}
