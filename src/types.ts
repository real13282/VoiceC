export interface AudioDeviceInfo {
  id: string;
  name: string;
  isDefault: boolean;
  isVirtualCable: boolean;
  defaultSampleRate: number;
  channels: number;
}

export interface DeviceList {
  inputs: AudioDeviceInfo[];
  outputs: AudioDeviceInfo[];
  vbCableDetected: boolean;
}

export interface EngineConfig {
  inputDevice: string | null;
  outputDevice: string | null;
  monitorDevice: string | null;
  bufferSize: number;
}

export interface EngineStatus {
  running: boolean;
  inputName: string;
  outputName: string;
  monitorName: string | null;
  sampleRate: number;
  inputSampleRate: number;
  bufferFrames: number;
  usingFixedBuffer: boolean;
  notice: string | null;
}

export interface DspParamsSnapshot {
  masterBypass: boolean;
  inputGainDb: number;
  outputGainDb: number;
  dryWet: number;
  monitorEnabled: boolean;
  monitorGainDb: number;

  gateEnabled: boolean;
  gateThresholdDb: number;
  gateAttackMs: number;
  gateReleaseMs: number;
  compEnabled: boolean;
  compThresholdDb: number;
  compRatio: number;

  pitchEnabled: boolean;
  pitchSemitones: number;
  formantSemitones: number;
  formantCompensate: boolean;
  stretchQuality: number;

  eqEnabled: boolean;
  hpfFreqHz: number;
  lpfFreqHz: number;
  eqLowDb: number;
  eqMidDb: number;
  eqHighDb: number;

  ringEnabled: boolean;
  ringFreqHz: number;
  ringMix: number;

  distEnabled: boolean;
  bitDepth: number;
  downsample: number;
  drive: number;
  distMix: number;

  spaceEnabled: boolean;
  delayMs: number;
  delayFeedback: number;
  delayMix: number;
  reverbSize: number;
  reverbDamping: number;
  reverbMix: number;
}

export interface TelemetrySnapshot {
  inputPeak: number;
  inputRms: number;
  outputPeak: number;
  outputRms: number;
  gateGain: number;
  limiterGrDb: number;
  latencyMs: number;
  stretchActive: boolean;
  sampleRate: number;
  bufferFrames: number;
  xruns: number;
  running: boolean;
}

export interface VoicePreset {
  id: string;
  name: string;
  tag: string;
  params: Partial<DspParamsSnapshot>;
}
