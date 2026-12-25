/**
 * Session-scoped microphone capture for cloud ASR and repeatable local benchmarks.
 * Nothing is uploaded by this module. Call recordSpeechWav only after an explicit
 * user action, then pass the returned WAV to the native ASR adapter.
 */

export type SpeechWav = {
  mimeType: "audio/wav";
  sampleRate: 16000;
  channels: 1;
  durationMs: number;
  audioBase64: string;
};

const TARGET_SAMPLE_RATE = 16_000;
const MAX_RECORDING_MS = 30_000;
const MAX_WAV_BYTES = 1_000_000;

function encodePcm16Wav(samples: Float32Array, sampleRate: number): Uint8Array {
  const bytesPerSample = 2;
  const dataBytes = samples.length * bytesPerSample;
  const buffer = new ArrayBuffer(44 + dataBytes);
  const view = new DataView(buffer);
  const writeText = (offset: number, value: string) => {
    for (let i = 0; i < value.length; i += 1) view.setUint8(offset + i, value.charCodeAt(i));
  };

  writeText(0, "RIFF");
  view.setUint32(4, 36 + dataBytes, true);
  writeText(8, "WAVE");
  writeText(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * bytesPerSample, true);
  view.setUint16(32, bytesPerSample, true);
  view.setUint16(34, 16, true);
  writeText(36, "data");
  view.setUint32(40, dataBytes, true);

  for (let i = 0; i < samples.length; i += 1) {
    const clamped = Math.max(-1, Math.min(1, samples[i]));
    view.setInt16(44 + i * 2, clamped < 0 ? clamped * 0x8000 : clamped * 0x7fff, true);
  }
  return new Uint8Array(buffer);
}

function resampleMono(input: Float32Array, inputRate: number, outputRate: number): Float32Array {
  if (inputRate === outputRate) return input;
  const outputLength = Math.floor(input.length * outputRate / inputRate);
  const output = new Float32Array(outputLength);
  const ratio = inputRate / outputRate;
  for (let i = 0; i < outputLength; i += 1) {
    const position = i * ratio;
    const left = Math.floor(position);
    const right = Math.min(left + 1, input.length - 1);
    const fraction = position - left;
    output[i] = input[left] * (1 - fraction) + input[right] * fraction;
  }
  return output;
}

function toBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunkSize = 0x8000;
  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(offset, Math.min(offset + chunkSize, bytes.length)));
  }
  return btoa(binary);
}

/** Capture one user-requested clip. Microphone tracks are always stopped before resolving. */
export async function recordSpeechWav(options: {
  maxDurationMs?: number;
  silenceTimeoutMs?: number;
  noSpeechTimeoutMs?: number;
  signal?: AbortSignal;
} = {}): Promise<SpeechWav> {
  const maxDurationMs = options.maxDurationMs ?? MAX_RECORDING_MS;
  const signal = options.signal;
  const silenceTimeoutMs = options.silenceTimeoutMs ?? 1000;
  const noSpeechTimeoutMs = options.noSpeechTimeoutMs ?? 5000;
  if (!navigator.mediaDevices?.getUserMedia) {
    throw new Error("当前系统不支持麦克风录音。");
  }
  if (signal?.aborted) throw new Error("录音已取消。");
  if (!Number.isFinite(maxDurationMs) || maxDurationMs < 1000 || maxDurationMs > MAX_RECORDING_MS) {
    throw new Error("录音时长必须在 1 到 30 秒之间。");
  }

  const stream = await navigator.mediaDevices.getUserMedia({
    audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true },
    video: false,
  });

  let audioContext: AudioContext | null = null;
  let monitorTimer = 0;
  let stopTimer = 0;
  let onAbort: (() => void) | undefined;
  try {
    audioContext = new AudioContext({ sampleRate: TARGET_SAMPLE_RATE });
    if (signal?.aborted) throw new Error("录音已取消。");
    if (audioContext.state === "suspended") await audioContext.resume();
    if (signal?.aborted) throw new Error("录音已取消。");
    const source = audioContext.createMediaStreamSource(stream);
    const analyser = audioContext.createAnalyser();
    analyser.fftSize = 1024;
    source.connect(analyser);
    const samples = new Uint8Array(analyser.fftSize);
    const startedAt = performance.now();
    let lastVoiceAt = startedAt;
    let hasSpeech = false;
    const recorder = new MediaRecorder(stream);
    const chunks: BlobPart[] = [];
    const recorded = new Promise<Blob>((resolve, reject) => {
      recorder.onerror = () => reject(new Error("麦克风录音失败。"));
      recorder.ondataavailable = event => { if (event.data.size > 0) chunks.push(event.data); };
      recorder.onstop = () => resolve(new Blob(chunks, { type: recorder.mimeType || "audio/webm" }));
    });

    recorder.start(250);
    const stopReason = await new Promise<"max" | "silence" | "no-speech" | "abort">(resolve => {
      stopTimer = window.setTimeout(() => resolve("max"), maxDurationMs);
      onAbort = () => resolve("abort");
      signal?.addEventListener("abort", onAbort, { once: true });
      monitorTimer = window.setInterval(() => {
        analyser.getByteTimeDomainData(samples);
        let energy = 0;
        for (let i = 0; i < samples.length; i += 1) {
          const normalized = (samples[i] - 128) / 128;
          energy += normalized * normalized;
        }
        const rms = Math.sqrt(energy / samples.length);
        const now = performance.now();
        if (rms >= 0.025) {
          hasSpeech = true;
          lastVoiceAt = now;
        } else if (!hasSpeech && now - startedAt >= noSpeechTimeoutMs) {
          resolve("no-speech");
        } else if (hasSpeech && now - lastVoiceAt >= silenceTimeoutMs && now - startedAt >= 1000) {
          resolve("silence");
        }
      }, 100);
    });
    window.clearTimeout(stopTimer);
    window.clearInterval(monitorTimer);
    if (onAbort) signal?.removeEventListener("abort", onAbort);
    if (recorder.state !== "inactive") recorder.stop();
    if (stopReason === "abort" || signal?.aborted) throw new Error("录音已取消。");
    if (stopReason === "no-speech") throw new Error("暂时没有听到语音，请再说一次。");
    const blob = await recorded;
    if (blob.size === 0) throw new Error("没有录到有效语音，请重试。");

    const decoded = await audioContext.decodeAudioData(await blob.arrayBuffer());
    const mono = new Float32Array(decoded.length);
    for (let channel = 0; channel < decoded.numberOfChannels; channel += 1) {
      const samples = decoded.getChannelData(channel);
      for (let i = 0; i < samples.length; i += 1) mono[i] += samples[i] / decoded.numberOfChannels;
    }
    const resampled = resampleMono(mono, decoded.sampleRate, TARGET_SAMPLE_RATE);
    const wav = encodePcm16Wav(resampled, TARGET_SAMPLE_RATE);
    if (wav.byteLength > MAX_WAV_BYTES) throw new Error("录音文件过大，请缩短语音后重试。");

    return {
      mimeType: "audio/wav",
      sampleRate: TARGET_SAMPLE_RATE,
      channels: 1,
      durationMs: Math.round(resampled.length * 1000 / TARGET_SAMPLE_RATE),
      audioBase64: toBase64(wav),
    };
  } finally {
    window.clearTimeout(stopTimer);
    window.clearInterval(monitorTimer);
    if (onAbort) signal?.removeEventListener("abort", onAbort);
    stream.getTracks().forEach(track => track.stop());
    if (audioContext && audioContext.state !== "closed") await audioContext.close();
  }
}
