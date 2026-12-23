pub mod resampler;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, Device, Sample, SampleFormat, SampleRate, Stream, StreamConfig,
    SupportedBufferSize,
};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::HeapRb;
use serde::{Deserialize, Serialize};

use crate::dsp::{DspChain, MAX_BLOCK_SIZE};
use crate::params::{db_to_lin, AudioTelemetry, DspParams};
use resampler::StreamingResampler;

const PREFERRED_SAMPLE_RATE: u32 = 48_000;
const RING_CAPACITY: usize = 16_384;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub is_virtual_cable: bool,
    pub default_sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceList {
    pub inputs: Vec<AudioDeviceInfo>,
    pub outputs: Vec<AudioDeviceInfo>,
    pub vb_cable_detected: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineConfig {
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    pub monitor_device: Option<String>,
    #[serde(default = "default_buffer_size")]
    pub buffer_size: u32,
}

fn default_buffer_size() -> u32 {
    256
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub running: bool,
    pub input_name: String,
    pub output_name: String,
    pub monitor_name: Option<String>,
    pub sample_rate: u32,
    pub input_sample_rate: u32,
    pub buffer_frames: u32,
    pub using_fixed_buffer: bool,
    pub notice: Option<String>,
}

fn is_virtual_cable_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("cable input")
        || lower.contains("vb-audio")
        || lower.contains("voicemeeter")
        || lower.contains("virtual")
}

pub fn list_devices() -> Result<DeviceList, String> {
    let host = cpal::default_host();

    let default_in = host.default_input_device().and_then(|d| d.name().ok());
    let default_out = host.default_output_device().and_then(|d| d.name().ok());

    let mut inputs = Vec::new();
    if let Ok(devs) = host.input_devices() {
        for dev in devs {
            if let Ok(name) = dev.name() {
                let (sr, ch) = dev
                    .default_input_config()
                    .map(|c| (c.sample_rate().0, c.channels()))
                    .unwrap_or((48_000, 1));
                let is_default = default_in.as_deref() == Some(name.as_str());
                let is_virtual = is_virtual_cable_name(&name);
                inputs.push(AudioDeviceInfo {
                    id: name.clone(),
                    name,
                    is_default,
                    is_virtual_cable: is_virtual,
                    default_sample_rate: sr,
                    channels: ch,
                });
            }
        }
    }

    let mut outputs = Vec::new();
    let mut vb_cable_detected = false;
    if let Ok(devs) = host.output_devices() {
        for dev in devs {
            if let Ok(name) = dev.name() {
                let (sr, ch) = dev
                    .default_output_config()
                    .map(|c| (c.sample_rate().0, c.channels()))
                    .unwrap_or((48_000, 2));
                let is_default = default_out.as_deref() == Some(name.as_str());
                let is_virtual = is_virtual_cable_name(&name);
                if is_virtual {
                    vb_cable_detected = true;
                }
                outputs.push(AudioDeviceInfo {
                    id: name.clone(),
                    name,
                    is_default,
                    is_virtual_cable: is_virtual,
                    default_sample_rate: sr,
                    channels: ch,
                });
            }
        }
    }

    Ok(DeviceList {
        inputs,
        outputs,
        vb_cable_detected,
    })
}

fn find_input_device(name: Option<&str>) -> Result<(Device, String), String> {
    let host = cpal::default_host();
    if let Some(target) = name.filter(|s| !s.is_empty()) {
        if let Ok(devs) = host.input_devices() {
            for d in devs {
                if d.name().ok().as_deref() == Some(target) {
                    return Ok((d, target.to_string()));
                }
            }
        }
        return Err(format!("No se encontró el micrófono: {target}"));
    }
    let dev = host
        .default_input_device()
        .ok_or_else(|| "No hay micrófono predeterminado disponible".to_string())?;
    let n = dev.name().unwrap_or_else(|_| "Micrófono".to_string());
    Ok((dev, n))
}

fn find_output_device(name: Option<&str>) -> Result<(Device, String), String> {
    let host = cpal::default_host();
    if let Some(target) = name.filter(|s| !s.is_empty()) {
        if let Ok(devs) = host.output_devices() {
            for d in devs {
                if d.name().ok().as_deref() == Some(target) {
                    return Ok((d, target.to_string()));
                }
            }
        }
        return Err(format!("No se encontró la salida de audio: {target}"));
    }
    let dev = host
        .default_output_device()
        .ok_or_else(|| "No hay salida de audio predeterminada disponible".to_string())?;
    let n = dev.name().unwrap_or_else(|_| "Salida".to_string());
    Ok((dev, n))
}

fn choose_input_config(device: &Device, requested_buf: u32) -> Result<(StreamConfig, SampleFormat, bool), String> {
    let default_cfg = device
        .default_input_config()
        .map_err(|e| format!("Error leyendo config de entrada: {e}"))?;
    let mut format = default_cfg.sample_format();
    let mut rate = default_cfg.sample_rate();
    let mut channels = default_cfg.channels();
    let mut can_fix = matches!(
        default_cfg.buffer_size(),
        SupportedBufferSize::Range { min, max } if requested_buf >= *min && requested_buf <= *max
    );

    if rate.0 != PREFERRED_SAMPLE_RATE {
        if let Ok(mut ranges) = device.supported_input_configs() {
            if let Some(r) = ranges.find(|r| {
                r.min_sample_rate().0 <= PREFERRED_SAMPLE_RATE
                    && r.max_sample_rate().0 >= PREFERRED_SAMPLE_RATE
                    && matches!(
                        r.sample_format(),
                        SampleFormat::F32 | SampleFormat::I16 | SampleFormat::U16
                    )
            }) {
                rate = SampleRate(PREFERRED_SAMPLE_RATE);
                format = r.sample_format();
                channels = r.channels();
                can_fix = matches!(
                    r.buffer_size(),
                    SupportedBufferSize::Range { min, max } if requested_buf >= *min && requested_buf <= *max
                );
            }
        }
    }

    let cfg = StreamConfig {
        channels,
        sample_rate: rate,
        buffer_size: if can_fix {
            BufferSize::Fixed(requested_buf)
        } else {
            BufferSize::Default
        },
    };
    Ok((cfg, format, can_fix))
}

fn choose_output_config(device: &Device, requested_buf: u32) -> Result<(StreamConfig, SampleFormat, bool), String> {
    let default_cfg = device
        .default_output_config()
        .map_err(|e| format!("Error leyendo config de salida: {e}"))?;
    let mut format = default_cfg.sample_format();
    let mut rate = default_cfg.sample_rate();
    let mut channels = default_cfg.channels();
    let mut can_fix = matches!(
        default_cfg.buffer_size(),
        SupportedBufferSize::Range { min, max } if requested_buf >= *min && requested_buf <= *max
    );

    if rate.0 != PREFERRED_SAMPLE_RATE {
        if let Ok(mut ranges) = device.supported_output_configs() {
            if let Some(r) = ranges.find(|r| {
                r.min_sample_rate().0 <= PREFERRED_SAMPLE_RATE
                    && r.max_sample_rate().0 >= PREFERRED_SAMPLE_RATE
                    && matches!(
                        r.sample_format(),
                        SampleFormat::F32 | SampleFormat::I16 | SampleFormat::U16
                    )
            }) {
                rate = SampleRate(PREFERRED_SAMPLE_RATE);
                format = r.sample_format();
                channels = r.channels();
                can_fix = matches!(
                    r.buffer_size(),
                    SupportedBufferSize::Range { min, max } if requested_buf >= *min && requested_buf <= *max
                );
            }
        }
    }

    let cfg = StreamConfig {
        channels,
        sample_rate: rate,
        buffer_size: if can_fix {
            BufferSize::Fixed(requested_buf)
        } else {
            BufferSize::Default
        },
    };
    Ok((cfg, format, can_fix))
}

fn build_input_stream<T>(
    device: &Device,
    config: &StreamConfig,
    mut producer: ringbuf::HeapProd<f32>,
    wake_threshold: usize,
    dsp_thread: thread::Thread,
    telemetry: Arc<AudioTelemetry>,
) -> Result<Stream, cpal::BuildStreamError>
where
    T: Sample + cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    let inv_ch = 1.0 / (channels as f32);
    let err_tel = telemetry.clone();
    let data_tel = telemetry;

    device.build_input_stream(
        config,
        move |data: &[T], _| {
            let mut overrun = false;
            for frame in data.chunks_exact(channels) {
                let mut sum = 0.0_f32;
                for &s in frame {
                    sum += f32::from_sample(s);
                }
                if producer.try_push(sum * inv_ch).is_err() {
                    overrun = true;
                }
            }
            if overrun {
                data_tel.xruns.fetch_add(1, Ordering::Relaxed);
            }
            if producer.occupied_len() >= wake_threshold {
                dsp_thread.unpark();
            }
        },
        move |err| {
            eprintln!("VoiceC input stream error: {err}");
            err_tel.xruns.fetch_add(1, Ordering::Relaxed);
        },
        None,
    )
}

fn build_output_stream<T>(
    device: &Device,
    config: &StreamConfig,
    mut consumer: ringbuf::HeapCons<f32>,
    max_queued: usize,
    monitor_params: Option<Arc<DspParams>>,
    telemetry: Arc<AudioTelemetry>,
) -> Result<Stream, cpal::BuildStreamError>
where
    T: Sample + cpal::SizedSample + cpal::FromSample<f32>,
{
    let channels = config.channels.max(1) as usize;
    let mut last_sample = 0.0_f32;
    let err_tel = telemetry.clone();
    let data_tel = telemetry;

    device.build_output_stream(
        config,
        move |data: &mut [T], _| {
            // Clock-drift protection: if queued samples exceed threshold, drop oldest excess
            let occupied = consumer.occupied_len();
            if occupied > max_queued {
                let to_drop = occupied - max_queued / 2;
                let _ = consumer.skip(to_drop);
            }

            let mon_gain = if let Some(ref p) = monitor_params {
                if p.monitor_enabled.load(Ordering::Relaxed) {
                    db_to_lin(p.monitor_gain_db.load())
                } else {
                    0.0
                }
            } else {
                1.0
            };

            let mut underrun = false;
            for frame in data.chunks_exact_mut(channels) {
                let s = match consumer.try_pop() {
                    Some(v) => {
                        last_sample = v;
                        v
                    }
                    None => {
                        underrun = true;
                        // Smooth fade to zero avoids harsh clicks on underrun
                        last_sample *= 0.92;
                        last_sample
                    }
                };
                let out_f32 = (s * mon_gain).clamp(-0.99, 0.99);
                let out_sample = T::from_sample(out_f32);
                for ch in frame.iter_mut() {
                    *ch = out_sample;
                }
            }
            if underrun && monitor_params.is_none() {
                data_tel.xruns.fetch_add(1, Ordering::Relaxed);
            }
        },
        move |err| {
            eprintln!("VoiceC output stream error: {err}");
            err_tel.xruns.fetch_add(1, Ordering::Relaxed);
        },
        None,
    )
}

fn try_build_input(
    device: &Device,
    cfg: &StreamConfig,
    format: SampleFormat,
    prod: ringbuf::HeapProd<f32>,
    wake: usize,
    dsp_thread: thread::Thread,
    telemetry: Arc<AudioTelemetry>,
) -> Result<Stream, cpal::BuildStreamError> {
    match format {
        SampleFormat::F32 => {
            build_input_stream::<f32>(device, cfg, prod, wake, dsp_thread, telemetry)
        }
        SampleFormat::I16 => {
            build_input_stream::<i16>(device, cfg, prod, wake, dsp_thread, telemetry)
        }
        SampleFormat::U16 => {
            build_input_stream::<u16>(device, cfg, prod, wake, dsp_thread, telemetry)
        }
        _ => build_input_stream::<f32>(device, cfg, prod, wake, dsp_thread, telemetry),
    }
}

fn try_build_output(
    device: &Device,
    cfg: &StreamConfig,
    format: SampleFormat,
    cons: ringbuf::HeapCons<f32>,
    max_queued: usize,
    monitor_params: Option<Arc<DspParams>>,
    telemetry: Arc<AudioTelemetry>,
) -> Result<Stream, cpal::BuildStreamError> {
    match format {
        SampleFormat::F32 => {
            build_output_stream::<f32>(device, cfg, cons, max_queued, monitor_params, telemetry)
        }
        SampleFormat::I16 => {
            build_output_stream::<i16>(device, cfg, cons, max_queued, monitor_params, telemetry)
        }
        SampleFormat::U16 => {
            build_output_stream::<u16>(device, cfg, cons, max_queued, monitor_params, telemetry)
        }
        _ => build_output_stream::<f32>(device, cfg, cons, max_queued, monitor_params, telemetry),
    }
}

struct ActivePipeline {
    stop_flag: Arc<AtomicBool>,
    dsp_handle: Option<JoinHandle<()>>,
    _in_stream: Stream,
    _out_stream: Stream,
    _mon_stream: Option<Stream>,
    telemetry: Arc<AudioTelemetry>,
}

impl ActivePipeline {
    fn stop(mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.dsp_handle.take() {
            h.thread().unpark();
            let _ = h.join();
        }
        self.telemetry.running.store(false, Ordering::Relaxed);
        self.telemetry.reset_meters();
        // Streams drop cleanly here
    }
}

impl Drop for ActivePipeline {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.dsp_handle.take() {
            h.thread().unpark();
            let _ = h.join();
        }
        self.telemetry.running.store(false, Ordering::Relaxed);
    }
}

fn start_pipeline(
    config: EngineConfig,
    params: Arc<DspParams>,
    telemetry: Arc<AudioTelemetry>,
) -> Result<(ActivePipeline, EngineStatus), String> {
    match start_pipeline_inner(config.clone(), params.clone(), telemetry.clone(), true) {
        Ok(ok) => Ok(ok),
        Err(err) if err.starts_with("__FIXED_BUF_FAIL__:") => {
            start_pipeline_inner(config, params, telemetry, false)
        }
        Err(err) => Err(err),
    }
}

fn start_pipeline_inner(
    config: EngineConfig,
    params: Arc<DspParams>,
    telemetry: Arc<AudioTelemetry>,
    allow_fixed_buffer: bool,
) -> Result<(ActivePipeline, EngineStatus), String> {
    let block_size = match config.buffer_size {
        128 | 256 | 512 => config.buffer_size,
        _ => 256,
    };

    let (in_dev, in_name) = find_input_device(config.input_device.as_deref())?;
    let (out_dev, out_name) = find_output_device(config.output_device.as_deref())?;

    let mut notice: Option<String> = None;
    let monitor_req = config
        .monitor_device
        .as_deref()
        .filter(|s| !s.is_empty());
    let monitor_pair = if let Some(mname) = monitor_req {
        if mname == out_name {
            notice = Some(
                "Los audífonos coinciden con la salida principal; se evita abrir el mismo dispositivo dos veces."
                    .to_string(),
            );
            None
        } else {
            Some(find_output_device(Some(mname))?)
        }
    } else {
        None
    };

    let (mut in_cfg, in_fmt, in_fixed) = choose_input_config(&in_dev, block_size)?;
    let (mut out_cfg, out_fmt, out_fixed) = choose_output_config(&out_dev, block_size)?;
    if !allow_fixed_buffer {
        in_cfg.buffer_size = BufferSize::Default;
        out_cfg.buffer_size = BufferSize::Default;
    }

    let in_sr = in_cfg.sample_rate.0 as f32;
    let dsp_sr = out_cfg.sample_rate.0 as f32;

    let mon_cfg_pair = if let Some((ref mdev, ref mname)) = monitor_pair {
        let (mcfg, mfmt, mfixed) = choose_output_config(mdev, block_size)?;
        Some((mdev, mname.clone(), mcfg, mfmt, mfixed))
    } else {
        None
    };

    let (in_prod, mut in_cons) = HeapRb::<f32>::new(RING_CAPACITY).split();
    let (mut out_prod, out_cons) = HeapRb::<f32>::new(RING_CAPACITY).split();
    let (mut mon_prod, mon_cons) = if mon_cfg_pair.is_some() {
        let (p, c) = HeapRb::<f32>::new(RING_CAPACITY).split();
        (Some(p), Some(c))
    } else {
        (None, None)
    };

    let stop_flag = Arc::new(AtomicBool::new(false));
    let dsp_stop = stop_flag.clone();
    let dsp_params = params.clone();
    let dsp_tel = telemetry.clone();
    let mon_sr = mon_cfg_pair
        .as_ref()
        .map(|(_, _, c, _, _)| c.sample_rate.0 as f32)
        .unwrap_or(dsp_sr);

    telemetry.xruns.store(0, Ordering::Relaxed);
    telemetry.sample_rate.store(out_cfg.sample_rate.0, Ordering::Relaxed);
    telemetry.buffer_frames.store(block_size, Ordering::Relaxed);

    // Pre-allocate DSP buffers and spawn dedicated processing thread
    let dsp_block = (block_size as usize).min(MAX_BLOCK_SIZE);
    let dsp_handle = thread::Builder::new()
        .name("voicec-dsp".to_string())
        .spawn(move || {
            let mut chain = DspChain::new(dsp_sr);
            let mut in_resampler = StreamingResampler::new(in_sr, dsp_sr);
            let mut mon_resampler = StreamingResampler::new(dsp_sr, mon_sr);

            let mut raw_in = vec![0.0_f32; MAX_BLOCK_SIZE];
            let mut dsp_in = vec![0.0_f32; dsp_block];
            let mut dsp_out = vec![0.0_f32; dsp_block];
            let mut mon_out = vec![0.0_f32; MAX_BLOCK_SIZE];

            let mut raw_fill = 0usize;
            let needed_in = (in_resampler.approx_input_for(dsp_block) + 2)
                .max(dsp_block)
                .min(MAX_BLOCK_SIZE);
            let base_latency_ms = (dsp_block as f32 * 2.0) * 1000.0 / dsp_sr;

            while !dsp_stop.load(Ordering::Acquire) {
                let mut processed_any = false;

                while in_cons.occupied_len() >= if in_resampler.is_bypass() { dsp_block } else { needed_in.saturating_sub(raw_fill) }
                {
                    if in_resampler.is_bypass() {
                        for s in dsp_in.iter_mut() {
                            *s = in_cons.try_pop().unwrap_or(0.0);
                        }
                    } else {
                        while raw_fill < needed_in {
                            match in_cons.try_pop() {
                                Some(v) => {
                                    raw_in[raw_fill] = v;
                                    raw_fill += 1;
                                }
                                None => break,
                            }
                        }
                        if raw_fill < needed_in {
                            break;
                        }
                        let (consumed, produced) =
                            in_resampler.process(&raw_in[..raw_fill], &mut dsp_in[..dsp_block]);
                        if consumed > 0 && consumed < raw_fill {
                            raw_in.copy_within(consumed..raw_fill, 0);
                            raw_fill -= consumed;
                        } else if consumed >= raw_fill {
                            raw_fill = 0;
                        }
                        if produced < dsp_block {
                            dsp_in[produced..dsp_block].fill(0.0);
                        }
                    }

                    let stretch_active =
                        chain.process_block(&dsp_in, &mut dsp_out, &dsp_params, &dsp_tel);

                    let total_latency = base_latency_ms
                        + if stretch_active {
                            chain.stretch_latency_ms()
                        } else {
                            0.0
                        };
                    dsp_tel.latency_ms.store(total_latency);

                    for &s in &dsp_out {
                        let _ = out_prod.try_push(s);
                    }

                    if let Some(ref mut mp) = mon_prod {
                        if mon_resampler.is_bypass() {
                            for &s in &dsp_out {
                                let _ = mp.try_push(s);
                            }
                        } else {
                            let max_mon_out = ((dsp_block as f64) / mon_resampler.ratio())
                                .ceil() as usize
                                + 8;
                            let out_len = max_mon_out.min(MAX_BLOCK_SIZE);
                            let (_, produced) =
                                mon_resampler.process(&dsp_out, &mut mon_out[..out_len]);
                            for &s in &mon_out[..produced] {
                                let _ = mp.try_push(s);
                            }
                        }
                    }
                    processed_any = true;
                }

                if !processed_any {
                    // Immediate wakeup from capture callback via unpark(); timeout handles shutdown cleanly
                    thread::park_timeout(Duration::from_millis(8));
                }
            }
        })
        .map_err(|e| format!("Error creando hilo DSP: {e}"))?;

    let dsp_thread = dsp_handle.thread().clone();
    let max_queued = (dsp_block * 4).max(1024);

    // Build capture stream (retry with BufferSize::Default if Fixed is rejected by driver)
    let in_stream = match try_build_input(
        &in_dev,
        &in_cfg,
        in_fmt,
        in_prod,
        dsp_block,
        dsp_thread.clone(),
        telemetry.clone(),
    ) {
        Ok(s) => s,
        Err(e) if allow_fixed_buffer && matches!(in_cfg.buffer_size, BufferSize::Fixed(_)) => {
            stop_flag.store(true, Ordering::Release);
            dsp_thread.unpark();
            let _ = dsp_handle.join();
            return Err(format!("__FIXED_BUF_FAIL__:{e}"));
        }
        Err(e) => {
            stop_flag.store(true, Ordering::Release);
            dsp_thread.unpark();
            let _ = dsp_handle.join();
            return Err(format!("Error abriendo micrófono ({in_name}): {e}"));
        }
    };

    // Build primary output stream
    let out_stream = match try_build_output(
        &out_dev,
        &out_cfg,
        out_fmt,
        out_cons,
        max_queued,
        None,
        telemetry.clone(),
    ) {
        Ok(s) => s,
        Err(e) if allow_fixed_buffer && matches!(out_cfg.buffer_size, BufferSize::Fixed(_)) => {
            stop_flag.store(true, Ordering::Release);
            dsp_thread.unpark();
            let _ = dsp_handle.join();
            return Err(format!("__FIXED_BUF_FAIL__:{e}"));
        }
        Err(e) => {
            stop_flag.store(true, Ordering::Release);
            dsp_thread.unpark();
            let _ = dsp_handle.join();
            return Err(format!("Error abriendo salida principal ({out_name}): {e}"));
        }
    };

    // Build optional monitor stream
    let mut monitor_name_out: Option<String> = None;
    let mon_stream = if let (Some((mdev, mname, mut mcfg, mfmt, _)), Some(mc)) =
        (mon_cfg_pair, mon_cons)
    {
        let mon_max_queued = ((max_queued as f64) * (mcfg.sample_rate.0 as f64 / dsp_sr as f64))
            .ceil() as usize;
        if matches!(mcfg.buffer_size, BufferSize::Fixed(_)) {
            // Keep monitor conservative to avoid device rejection on consumer headphones
            mcfg.buffer_size = BufferSize::Default;
        }
        match try_build_output(
            mdev,
            &mcfg,
            mfmt,
            mc,
            mon_max_queued.max(1024),
            Some(params.clone()),
            telemetry.clone(),
        ) {
            Ok(s) => {
                monitor_name_out = Some(mname);
                Some(s)
            }
            Err(e) => {
                notice = Some(format!(
                    "No se pudo abrir el monitoreo ({mname}): {e}. El motor sigue activo."
                ));
                None
            }
        }
    } else {
        None
    };

    in_stream
        .play()
        .map_err(|e| format!("Error iniciando captura ({in_name}): {e}"))?;
    out_stream
        .play()
        .map_err(|e| format!("Error iniciando salida ({out_name}): {e}"))?;
    if let Some(ref ms) = mon_stream {
        if let Err(e) = ms.play() {
            notice = Some(format!("Error iniciando monitoreo: {e}"));
        }
    }

    telemetry.running.store(true, Ordering::Relaxed);

    let status = EngineStatus {
        running: true,
        input_name: in_name,
        output_name: out_name,
        monitor_name: monitor_name_out,
        sample_rate: out_cfg.sample_rate.0,
        input_sample_rate: in_cfg.sample_rate.0,
        buffer_frames: block_size,
        using_fixed_buffer: allow_fixed_buffer && in_fixed && out_fixed,
        notice,
    };

    let pipeline = ActivePipeline {
        stop_flag,
        dsp_handle: Some(dsp_handle),
        _in_stream: in_stream,
        _out_stream: out_stream,
        _mon_stream: mon_stream,
        telemetry,
    };

    Ok((pipeline, status))
}

enum AudioCommand {
    ListDevices(SyncSender<Result<DeviceList, String>>),
    Start(EngineConfig, SyncSender<Result<EngineStatus, String>>),
    Stop(SyncSender<Result<(), String>>),
    Shutdown,
}

/// Thread-safe handle to the dedicated audio controller thread.
/// Owns all `!Send` `cpal::Stream` instances on a single thread so `AppState`
/// stays 100% `Send + Sync`.
#[derive(Clone)]
pub struct AudioEngineHandle {
    tx: Sender<AudioCommand>,
}

impl AudioEngineHandle {
    pub fn spawn(params: Arc<DspParams>, telemetry: Arc<AudioTelemetry>) -> Self {
        let (tx, rx): (Sender<AudioCommand>, Receiver<AudioCommand>) = mpsc::channel();
        thread::Builder::new()
            .name("voicec-audio-ctrl".to_string())
            .spawn(move || {
                let mut active: Option<ActivePipeline> = None;
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        AudioCommand::ListDevices(reply) => {
                            let _ = reply.send(list_devices());
                        }
                        AudioCommand::Start(cfg, reply) => {
                            if let Some(prev) = active.take() {
                                prev.stop();
                            }
                            match start_pipeline(cfg, params.clone(), telemetry.clone()) {
                                Ok((pipeline, status)) => {
                                    active = Some(pipeline);
                                    let _ = reply.send(Ok(status));
                                }
                                Err(e) => {
                                    telemetry.running.store(false, Ordering::Relaxed);
                                    telemetry.reset_meters();
                                    let _ = reply.send(Err(e));
                                }
                            }
                        }
                        AudioCommand::Stop(reply) => {
                            if let Some(prev) = active.take() {
                                prev.stop();
                            } else {
                                telemetry.running.store(false, Ordering::Relaxed);
                                telemetry.reset_meters();
                            }
                            let _ = reply.send(Ok(()));
                        }
                        AudioCommand::Shutdown => {
                            if let Some(prev) = active.take() {
                                prev.stop();
                            }
                            break;
                        }
                    }
                }
            })
            .expect("Failed to spawn VoiceC audio controller thread");

        Self { tx }
    }

    pub fn list_devices(&self) -> Result<DeviceList, String> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.tx
            .send(AudioCommand::ListDevices(reply_tx))
            .map_err(|_| "Controlador de audio detenido".to_string())?;
        reply_rx
            .recv()
            .map_err(|_| "Sin respuesta del controlador de audio".to_string())?
    }

    pub fn start(&self, config: EngineConfig) -> Result<EngineStatus, String> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.tx
            .send(AudioCommand::Start(config, reply_tx))
            .map_err(|_| "Controlador de audio detenido".to_string())?;
        reply_rx
            .recv()
            .map_err(|_| "Sin respuesta del controlador de audio".to_string())?
    }

    pub fn stop(&self) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.tx
            .send(AudioCommand::Stop(reply_tx))
            .map_err(|_| "Controlador de audio detenido".to_string())?;
        reply_rx
            .recv()
            .map_err(|_| "Sin respuesta del controlador de audio".to_string())?
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(AudioCommand::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_list_audio_devices_smoke() {
        let res = list_devices();
        assert!(res.is_ok(), "list_devices failed: {:?}", res.err());
    }
}
