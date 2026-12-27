// Berjalan di tab pendamping: merekam suara tab overlay dan mengirimnya ke Zionly lewat `kirimSuara`.
(async () => {
  const rekaman = await navigator.mediaDevices.getDisplayMedia({
    // Peramban mewajibkan gambar ikut diminta. Dibuat sekecil mungkin karena langsung dihentikan.
    video: { width: 16, height: 16, frameRate: 1 },
    audio: {
      // Suaranya hanya lewat mixer Zionly, tidak sekaligus ke speaker.
      suppressLocalAudioPlayback: true,
      echoCancellation: false,
      noiseSuppression: false,
      autoGainControl: false,
    },
  });
  rekaman.getVideoTracks().forEach((t) => t.stop());
  const [suara] = rekaman.getAudioTracks();
  if (!suara) throw new Error("tab tidak memberi suara");

  // Tanpa perangkat keluaran, supaya tetap berjalan di komputer yang tidak punya speaker.
  const audio = new AudioContext({ sampleRate: 48000, latencyHint: "playback", sinkId: { type: "none" } });
  const pengumpul = `registerProcessor("pengumpul", class extends AudioWorkletProcessor {
    constructor() {
      super();
      this.isi = new Int16Array(1920);
      this.n = 0;
      this.hening = 0;
    }
    process([[kiri, kanan = kiri]]) {
      if (!kiri) return true;
      const s16 = (v) => Math.max(-1, Math.min(1, v)) * 32767;
      for (let i = 0; i < kiri.length; i++) {
        this.isi[this.n++] = s16(kiri[i]);
        this.isi[this.n++] = s16(kanan[i]);
        if (this.n < this.isi.length) continue;
        this.n = 0;
        this.hening = this.isi.some((v) => v) ? 0 : this.hening + 1;
        // Overlay lebih sering diam: setelah ekornya habis, tidak ada yang perlu dikirim.
        if (this.hening < 10) this.port.postMessage(this.isi.slice());
      }
      return true;
    }
  });`;
  await audio.audioWorklet.addModule(URL.createObjectURL(new Blob([pengumpul], { type: "text/javascript" })));
  const simpul = new AudioWorkletNode(audio, "pengumpul", { channelCount: 2, channelCountMode: "explicit" });
  simpul.port.onmessage = (e) => kirimSuara(btoa(String.fromCharCode(...new Uint8Array(e.data.buffer))));
  audio.createMediaStreamSource(rekaman).connect(simpul);
  suara.onended = () => kirimSuara("");
  // Disimpan supaya tidak dibuang peramban selama tab ini terbuka.
  window.dipakai = [rekaman, audio, simpul];
  return audio.state;
})();
