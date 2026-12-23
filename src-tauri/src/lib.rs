pub mod audio;
pub mod dsp;
pub mod params;

use std::sync::Arc;

use audio::{AudioEngineHandle, DeviceList, EngineConfig, EngineStatus};
use params::{AudioTelemetry, DspParams, DspParamsSnapshot, TelemetrySnapshot};
use tauri::State;

pub struct AppState {
    pub engine: AudioEngineHandle,
    pub params: Arc<DspParams>,
    pub telemetry: Arc<AudioTelemetry>,
}

#[tauri::command]
fn list_audio_devices(state: State<'_, AppState>) -> Result<DeviceList, String> {
    state.engine.list_devices()
}

#[tauri::command]
fn start_audio(
    state: State<'_, AppState>,
    config: EngineConfig,
) -> Result<EngineStatus, String> {
    state.engine.start(config)
}

#[tauri::command]
fn stop_audio(state: State<'_, AppState>) -> Result<(), String> {
    state.engine.stop()
}

#[tauri::command]
fn get_params(state: State<'_, AppState>) -> DspParamsSnapshot {
    state.params.to_snapshot()
}

#[tauri::command]
fn apply_params(
    state: State<'_, AppState>,
    snapshot: DspParamsSnapshot,
) -> Result<(), String> {
    state.params.apply_snapshot(&snapshot);
    Ok(())
}

#[tauri::command]
fn set_param(
    state: State<'_, AppState>,
    key: String,
    value: f32,
) -> Result<(), String> {
    state.params.set_param(&key, value)
}

#[tauri::command]
fn get_telemetry(state: State<'_, AppState>) -> TelemetrySnapshot {
    state.telemetry.snapshot()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let params = Arc::new(DspParams::default());
    let telemetry = Arc::new(AudioTelemetry::default());
    let engine = AudioEngineHandle::spawn(params.clone(), telemetry.clone());
    let engine_for_exit = engine.clone();

    let app = tauri::Builder::default()
        .manage(AppState {
            engine,
            params,
            telemetry,
        })
        .invoke_handler(tauri::generate_handler![
            list_audio_devices,
            start_audio,
            stop_audio,
            get_params,
            apply_params,
            set_param,
            get_telemetry,
        ])
        .build(tauri::generate_context!())
        .expect("error building VoiceC Tauri application");

    app.run(move |_handle, event| {
        if let tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit = event {
            engine_for_exit.shutdown();
        }
    });
}
