/** Запись голоса для помощника: микрофон → WAV 16 кГц моно 16 бит. */

/** Частота, которую ждёт распознавание речи. */
export const VOICE_RATE = 16_000;
/** Предел записи, секунд: ядро принимает не больше минуты. */
export const VOICE_MAX_SECONDS = 55;

/** Собирает WAV PCM 16 бит моно из отсчётов −1…1. */
export function encodeWav(samples: Float32Array, rate = VOICE_RATE): Uint8Array {
  const bytes = new Uint8Array(44 + samples.length * 2);
  const view = new DataView(bytes.buffer);
  const text = (offset: number, value: string) => {
    for (let i = 0; i < value.length; i += 1) view.setUint8(offset + i, value.charCodeAt(i));
  };
  text(0, 'RIFF');
  view.setUint32(4, 36 + samples.length * 2, true);
  text(8, 'WAVE');
  text(12, 'fmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true); // PCM
  view.setUint16(22, 1, true); // моно
  view.setUint32(24, rate, true);
  view.setUint32(28, rate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  text(36, 'data');
  view.setUint32(40, samples.length * 2, true);
  samples.forEach((sample, index) => {
    const clamped = Math.max(-1, Math.min(1, sample));
    view.setInt16(44 + index * 2, clamped < 0 ? clamped * 0x8000 : clamped * 0x7fff, true);
  });
  return bytes;
}

/** Идущая запись; `stop()` отдаёт WAV и освобождает микрофон. */
export interface Recording {
  stop(): Promise<Uint8Array>;
}

/** Начинает запись с микрофона. */
export async function startRecording(): Promise<Recording> {
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true },
  });
  // Контекст сам приводит звук к 16 кГц.
  const context = new AudioContext({ sampleRate: VOICE_RATE });
  const source = context.createMediaStreamSource(stream);
  // shortcut: ScriptProcessor устарел, но работает без отдельного файла worklet;
  // перейти на AudioWorklet, если его уберут из WebView2.
  const processor = context.createScriptProcessor(4096, 1, 1);
  const chunks: Float32Array[] = [];
  let length = 0;
  processor.onaudioprocess = (event) => {
    if (length >= VOICE_RATE * VOICE_MAX_SECONDS) return;
    const chunk = new Float32Array(event.inputBuffer.getChannelData(0));
    chunks.push(chunk);
    length += chunk.length;
  };
  source.connect(processor);
  processor.connect(context.destination);
  return {
    async stop() {
      processor.disconnect();
      source.disconnect();
      stream.getTracks().forEach((track) => track.stop());
      await context.close();
      const samples = new Float32Array(length);
      let offset = 0;
      for (const chunk of chunks) {
        samples.set(chunk, offset);
        offset += chunk.length;
      }
      return encodeWav(samples);
    },
  };
}
