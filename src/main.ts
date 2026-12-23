import { invoke } from "@tauri-apps/api/core";
import { DEFAULT_PARAMS, VOICE_PRESETS } from "./presets";
import type {
  DeviceList,
  DspParamsSnapshot,
  EngineConfig,
  EngineStatus,
  TelemetrySnapshot,
} from "./types";

const STORAGE_KEY = "voicec_routing_v1";

interface SavedRouting {
  inputDevice: string | null;
  outputDevice: string | null;
  monitorDevice: string | null;
  bufferSize: number;
}

let state: DspParamsSnapshot = { ...DEFAULT_PARAMS };
let running = false;
let activePresetId = "clean";
let telemetryTimer: number | null = null;
let devicesCache: DeviceList | null = null;

// Elements
const selInput = document.getElementById("sel-input") as HTMLSelectElement;
const selOutput = document.getElementById("sel-output") as HTMLSelectElement;
const selMonitor = document.getElementById("sel-monitor") as HTMLSelectElement;
const selBuffer = document.getElementById("sel-buffer") as HTMLSelectElement;
const badgeVbCable = document.getElementById("badge-vbcable") as HTMLElement;
const vbCableBanner = document.getElementById("vbcable-banner") as HTMLElement;
const toastEl = document.getElementById("toast") as HTMLElement;

const btnPower = document.getElementById("btn-power") as HTMLButtonElement;
const btnPowerText = document.getElementById("btn-power-text") as HTMLElement;
const btnBypass = document.getElementById("btn-bypass") as HTMLButtonElement;
const btnMonitorToggle = document.getElementById("btn-monitor-toggle") as HTMLButtonElement;
const btnRefresh = document.getElementById("btn-refresh") as HTMLButtonElement;
const btnDismissBanner = document.getElementById("btn-dismiss-banner") as HTMLButtonElement;

const vuIn = document.getElementById("vu-in") as HTMLElement;
const vuOut = document.getElementById("vu-out") as HTMLElement;
const vuInDb = document.getElementById("vu-in-db") as HTMLElement;
const vuOutDb = document.getElementById("vu-out-db") as HTMLElement;
const ledGate = document.getElementById("led-gate") as HTMLElement;
const ledLim = document.getElementById("led-lim") as HTMLElement;
const limGr = document.getElementById("lim-gr") as HTMLElement;
const ledStretch = document.getElementById("led-stretch") as HTMLElement;

const statLatency = document.getElementById("stat-latency") as HTMLElement;
const statSr = document.getElementById("stat-sr") as HTMLElement;
const statBuf = document.getElementById("stat-buf") as HTMLElement;
const statXruns = document.getElementById("stat-xruns") as HTMLElement;

const presetsGrid = document.getElementById("presets-grid") as HTMLElement;

let toastTimeout: number | null = null;

function showToast(msg: string, isInfo = false): void {
  toastEl.textContent = msg;
  toastEl.classList.remove("hidden");
  toastEl.classList.toggle("info", isInfo);
  if (toastTimeout !== null) {
    window.clearTimeout(toastTimeout);
  }
  toastTimeout = window.setTimeout(() => {
    toastEl.classList.add("hidden");
  }, 6000);
}

function loadSavedRouting(): SavedRouting | null {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    return raw ? (JSON.parse(raw) as SavedRouting) : null;
  } catch {
    return null;
  }
}

function saveRouting(): void {
  const cfg: SavedRouting = {
    inputDevice: selInput.value || null,
    outputDevice: selOutput.value || null,
    monitorDevice: selMonitor.value || null,
    bufferSize: Number(selBuffer.value) || 256,
  };
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(cfg));
  } catch {
    // ignore storage errors
  }
}

function linToDb(lin: number): number {
  return 20 * Math.log10(Math.max(lin, 1e-5));
}

function dbToMeterPct(lin: number): number {
  const db = linToDb(lin);
  return Math.max(0, Math.min(100, ((db + 60) / 60) * 100));
}

function formatSliderValue(el: HTMLInputElement, value: number): string {
  const scale = Number(el.dataset.scale ?? "1");
  const decimals = Number(el.dataset.decimals ?? "1");
  const unit = el.dataset.unit ?? "";
  const signed = el.dataset.signed === "true";
  const scaled = value * scale;
  const fixed = scaled.toFixed(decimals);
  const prefix = signed && scaled > 0.0001 ? "+" : "";
  return `${prefix}${fixed}${unit}`;
}

function setParamRemote(key: string, value: number): void {
  invoke("set_param", { key, value }).catch((err) => {
    console.warn("set_param error", key, err);
  });
}

function renderParamsToDom(): void {
  // Sliders
  document.querySelectorAll<HTMLInputElement>("input[data-param]").forEach((input) => {
    const key = input.dataset.param as keyof DspParamsSnapshot;
    const val = Number(state[key]);
    if (Number.isFinite(val)) {
      input.value = String(val);
      const label = document.getElementById(`val-${key}`);
      if (label) {
        label.textContent = formatSliderValue(input, val);
      }
    }
  });

  // Toggles
  document.querySelectorAll<HTMLInputElement>("input[data-toggle]").forEach((cb) => {
    const key = cb.dataset.toggle as keyof DspParamsSnapshot;
    cb.checked = Boolean(state[key]);
  });

  // Quality segmented buttons
  document.querySelectorAll<HTMLButtonElement>(".seg-btn[data-quality]").forEach((btn) => {
    btn.classList.toggle("active", Number(btn.dataset.quality) === state.stretchQuality);
  });

  // Bypass & Monitor buttons
  btnBypass.classList.toggle("active", state.masterBypass);
  btnBypass.textContent = state.masterBypass ? "Bypass ON" : "Bypass";

  btnMonitorToggle.classList.toggle("on", state.monitorEnabled);
  btnMonitorToggle.textContent = state.monitorEnabled ? "Monitor ON" : "Monitor OFF";

  // Active preset highlight
  document.querySelectorAll<HTMLButtonElement>(".preset-btn").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.preset === activePresetId);
  });
}

function buildPresets(): void {
  presetsGrid.innerHTML = "";
  for (const preset of VOICE_PRESETS) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "preset-btn";
    btn.dataset.preset = preset.id;
    btn.innerHTML = `<span class="preset-name">${preset.name}</span><span class="preset-tag">${preset.tag}</span>`;
    btn.addEventListener("click", async () => {
      activePresetId = preset.id;
      state = {
        ...state,
        ...preset.params,
        masterBypass: false,
      };
      renderParamsToDom();
      try {
        await invoke("apply_params", { snapshot: state });
      } catch (err) {
        showToast(`Error aplicando preset: ${String(err)}`);
      }
    });
    presetsGrid.appendChild(btn);
  }
}

function bindControls(): void {
  // Range sliders (live updates + double-click reset)
  document.querySelectorAll<HTMLInputElement>("input[data-param]").forEach((input) => {
    const key = input.dataset.param as keyof DspParamsSnapshot;
    const updateVal = (val: number) => {
      (state as unknown as Record<string, number | boolean>)[key] = val;
      const label = document.getElementById(`val-${key}`);
      if (label) {
        label.textContent = formatSliderValue(input, val);
      }
      if (key !== "monitorGainDb") {
        activePresetId = "";
        document.querySelectorAll(".preset-btn").forEach((b) => b.classList.remove("active"));
      }
      setParamRemote(key, val);
    };

    input.addEventListener("input", () => updateVal(Number(input.value)));
    input.addEventListener("dblclick", () => {
      const def = Number(input.dataset.default ?? "0");
      input.value = String(def);
      updateVal(def);
    });
  });

  // Toggle switches
  document.querySelectorAll<HTMLInputElement>("input[data-toggle]").forEach((cb) => {
    const key = cb.dataset.toggle as keyof DspParamsSnapshot;
    cb.addEventListener("change", () => {
      const checked = cb.checked;
      (state as unknown as Record<string, number | boolean>)[key] = checked;
      activePresetId = "";
      document.querySelectorAll(".preset-btn").forEach((b) => b.classList.remove("active"));
      setParamRemote(key, checked ? 1 : 0);
    });
  });

  // Stretch quality buttons
  document.querySelectorAll<HTMLButtonElement>(".seg-btn[data-quality]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const q = Number(btn.dataset.quality ?? "0");
      state.stretchQuality = q;
      document
        .querySelectorAll<HTMLButtonElement>(".seg-btn[data-quality]")
        .forEach((b) => b.classList.toggle("active", b === btn));
      setParamRemote("stretchQuality", q);
    });
  });

  // Bypass
  btnBypass.addEventListener("click", () => {
    state.masterBypass = !state.masterBypass;
    renderParamsToDom();
    setParamRemote("masterBypass", state.masterBypass ? 1 : 0);
  });

  // Monitor toggle
  btnMonitorToggle.addEventListener("click", () => {
    state.monitorEnabled = !state.monitorEnabled;
    btnMonitorToggle.classList.toggle("on", state.monitorEnabled);
    btnMonitorToggle.textContent = state.monitorEnabled ? "Monitor ON" : "Monitor OFF";
    setParamRemote("monitorEnabled", state.monitorEnabled ? 1 : 0);
    if (state.monitorEnabled && !selMonitor.value) {
      showToast("Selecciona tus audífonos en el desplegable de monitoreo.", true);
    }
  });

  // Routing selectors
  const onRouteChange = () => {
    updateVbCableBadge();
    saveRouting();
    if (running) {
      void startEngine();
    }
  };
  selInput.addEventListener("change", onRouteChange);
  selOutput.addEventListener("change", onRouteChange);
  selMonitor.addEventListener("change", onRouteChange);
  selBuffer.addEventListener("change", onRouteChange);

  btnRefresh.addEventListener("click", () => {
    void refreshDevices();
  });

  btnPower.addEventListener("click", () => {
    if (running) {
      void stopEngine();
    } else {
      void startEngine();
    }
  });

  btnDismissBanner.addEventListener("click", () => {
    vbCableBanner.classList.add("hidden");
  });
}

function updateVbCableBadge(): void {
  const chosen = devicesCache?.outputs.find((d) => d.id === selOutput.value);
  badgeVbCable.classList.toggle("hidden", !chosen?.isVirtualCable);
}

async function refreshDevices(): Promise<void> {
  try {
    const list = await invoke<DeviceList>("list_audio_devices");
    devicesCache = list;
    const saved = loadSavedRouting();

    // Inputs
    selInput.innerHTML = "";
    if (list.inputs.length === 0) {
      selInput.innerHTML = `<option value="">(Sin micrófonos detectados)</option>`;
    } else {
      for (const dev of list.inputs) {
        const opt = document.createElement("option");
        opt.value = dev.id;
        opt.textContent = dev.isDefault ? `${dev.name} ★` : dev.name;
        selInput.appendChild(opt);
      }
      const savedOk = saved?.inputDevice && list.inputs.some((d) => d.id === saved.inputDevice);
      const def = list.inputs.find((d) => d.isDefault) ?? list.inputs[0];
      selInput.value = savedOk ? saved!.inputDevice! : def.id;
    }

    // Outputs (prefer VB-CABLE if present and not overridden)
    selOutput.innerHTML = "";
    if (list.outputs.length === 0) {
      selOutput.innerHTML = `<option value="">(Sin salidas detectadas)</option>`;
    } else {
      for (const dev of list.outputs) {
        const opt = document.createElement("option");
        opt.value = dev.id;
        const badge = dev.isVirtualCable ? " [Virtual]" : dev.isDefault ? " ★" : "";
        opt.textContent = `${dev.name}${badge}`;
        selOutput.appendChild(opt);
      }
      const savedOk = saved?.outputDevice && list.outputs.some((d) => d.id === saved.outputDevice);
      const vbc = list.outputs.find((d) => d.isVirtualCable);
      const def = list.outputs.find((d) => d.isDefault) ?? list.outputs[0];
      selOutput.value = savedOk ? saved!.outputDevice! : (vbc ?? def).id;
    }

    // Monitor (optional headphones)
    selMonitor.innerHTML = `<option value="">(Ninguno)</option>`;
    for (const dev of list.outputs) {
      const opt = document.createElement("option");
      opt.value = dev.id;
      opt.textContent = dev.isDefault ? `${dev.name} ★` : dev.name;
      selMonitor.appendChild(opt);
    }
    if (saved?.monitorDevice && list.outputs.some((d) => d.id === saved.monitorDevice)) {
      selMonitor.value = saved.monitorDevice;
    } else if (list.vbCableDetected) {
      const defOut = list.outputs.find((d) => d.isDefault && !d.isVirtualCable);
      if (defOut) selMonitor.value = defOut.id;
    }

    if (saved?.bufferSize && [128, 256, 512].includes(saved.bufferSize)) {
      selBuffer.value = String(saved.bufferSize);
    }

    vbCableBanner.classList.toggle("hidden", list.vbCableDetected);
    updateVbCableBadge();
  } catch (err) {
    showToast(`No se pudieron listar los dispositivos WASAPI: ${String(err)}`);
  }
}

async function startEngine(): Promise<void> {
  const cfg: EngineConfig = {
    inputDevice: selInput.value || null,
    outputDevice: selOutput.value || null,
    monitorDevice: selMonitor.value || null,
    bufferSize: Number(selBuffer.value) || 256,
  };
  btnPower.disabled = true;
  try {
    const status = await invoke<EngineStatus>("start_audio", { config: cfg });
    running = status.running;
    btnPower.classList.toggle("running", running);
    btnPowerText.textContent = running ? "Detener Motor" : "Iniciar Motor";
    statSr.textContent = `${(status.sampleRate / 1000).toFixed(status.sampleRate % 1000 === 0 ? 0 : 1)} kHz`;
    statBuf.textContent = String(status.bufferFrames);
    if (status.notice) {
      showToast(status.notice, true);
    }
    saveRouting();
    startTelemetryLoop();
  } catch (err) {
    running = false;
    btnPower.classList.remove("running");
    btnPowerText.textContent = "Iniciar Motor";
    showToast(String(err));
  } finally {
    btnPower.disabled = false;
  }
}

async function stopEngine(): Promise<void> {
  try {
    await invoke("stop_audio");
  } catch (err) {
    showToast(`Error deteniendo motor: ${String(err)}`);
  }
  running = false;
  btnPower.classList.remove("running");
  btnPowerText.textContent = "Iniciar Motor";
  stopTelemetryLoop();
  vuIn.style.width = "0%";
  vuOut.style.width = "0%";
  vuInDb.textContent = "-∞";
  vuOutDb.textContent = "-∞";
  ledGate.classList.remove("on");
  ledLim.classList.remove("on");
  ledStretch.classList.remove("on");
  limGr.textContent = "0.0";
  statLatency.textContent = "-- ms";
}

function startTelemetryLoop(): void {
  stopTelemetryLoop();
  telemetryTimer = window.setInterval(async () => {
    try {
      const t = await invoke<TelemetrySnapshot>("get_telemetry");
      if (!t.running) return;
      vuIn.style.width = `${dbToMeterPct(t.inputPeak).toFixed(1)}%`;
      vuOut.style.width = `${dbToMeterPct(t.outputPeak).toFixed(1)}%`;
      const inDb = linToDb(t.inputPeak);
      const outDb = linToDb(t.outputPeak);
      vuInDb.textContent = inDb <= -59 ? "-∞" : `${inDb.toFixed(0)}`;
      vuOutDb.textContent = outDb <= -59 ? "-∞" : `${outDb.toFixed(0)}`;

      ledGate.classList.toggle("on", t.gateGain > 0.25);
      ledLim.classList.toggle("on", t.limiterGrDb > 0.5);
      limGr.textContent = t.limiterGrDb.toFixed(1);
      ledStretch.classList.toggle("on", t.stretchActive);

      statLatency.textContent = `${t.latencyMs.toFixed(1)} ms`;
      statXruns.textContent = String(t.xruns);
    } catch {
      // transient IPC skip
    }
  }, 40);
}

function stopTelemetryLoop(): void {
  if (telemetryTimer !== null) {
    window.clearInterval(telemetryTimer);
    telemetryTimer = null;
  }
}

async function init(): Promise<void> {
  buildPresets();
  bindControls();
  try {
    state = await invoke<DspParamsSnapshot>("get_params");
  } catch {
    state = { ...DEFAULT_PARAMS };
  }
  renderParamsToDom();
  await refreshDevices();
}

window.addEventListener("DOMContentLoaded", () => {
  void init();
});
