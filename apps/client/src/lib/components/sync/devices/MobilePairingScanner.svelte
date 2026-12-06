<script lang="ts">
  import Camera from "@lucide/svelte/icons/camera";
  import { onMount, untrack } from "svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cameraAllowedWithoutAsking, PairingCameraScanner, type QrFrameDecoder } from "$lib/vault/pairing-camera";

  /**
   * Rear-camera scanner; the decoder decides which QR payload family it accepts (pairing by default). While
   * `disabled` is set it pauses between frames and resumes once it clears, keeping the camera running. With
   * `startOnRequest`, a screen that opens on the scanner shows a button in the dark preview instead of asking for the
   * camera as soon as it appears, unless the camera is already allowed or started earlier in this session.
   */
  let {
    disabled = false,
    startOnRequest = false,
    decode,
    label,
    onInvitation,
    onError,
  }: {
    disabled?: boolean;
    startOnRequest?: boolean;
    decode?: QrFrameDecoder;
    /** Accessible name of the preview; the pairing label is the default. */
    label?: string;
    onInvitation: (invitation: string) => void | Promise<void>;
    onError: (cause: unknown) => void;
  } = $props();

  const { t } = getLocalization();
  let video: HTMLVideoElement;
  let scanner: PairingCameraScanner | null = null;
  /** Where the camera is: waiting for the user's tap, starting, or showing frames that are being scanned. */
  let camera = $state<"waiting" | "starting" | "ready">("waiting");
  let stopped = false;
  /** Whether a scan was due while `disabled` was set, so clearing it schedules the next one. */
  let paused = false;
  let timer: ReturnType<typeof setTimeout> | null = null;

  /** Schedules the next frame scan, or pauses until `disabled` clears. */
  function scheduleScan(): void {
    if (stopped) return;
    if (disabled) {
      paused = true;
      return;
    }
    timer = setTimeout(() => {
      timer = null;
      void scan();
    }, 180);
  }

  /** Scans one frame and hands a decoded payload to `onInvitation`, or schedules the next frame. */
  async function scan(): Promise<void> {
    if (!scanner || stopped) return;
    if (disabled) {
      paused = true;
      return;
    }
    try {
      const invitation = await scanner.scanFrame();
      stopped = true;
      scanner.stop();
      await onInvitation(invitation);
    } catch {
      scheduleScan();
    }
  }

  /** Starts the camera, which asks for the camera permission the first time, then scans its frames. */
  function startCamera(): void {
    if (!scanner || stopped || camera !== "waiting") return;
    camera = "starting";
    const current = scanner;
    void current.start().then(() => {
      if (stopped) {
        current.stop();
        return;
      }
      camera = "ready";
      scheduleScan();
    }).catch((cause: unknown) => {
      camera = "waiting";
      onError(cause);
    });
  }

  /** Stops scanning and releases the camera. */
  function stop(): void {
    stopped = true;
    if (timer) clearTimeout(timer);
    scanner?.stop();
  }

  $effect(() => {
    if (disabled) return;
    untrack(() => {
      if (!paused) return;
      paused = false;
      scheduleScan();
    });
  });

  onMount(() => {
    scanner = new PairingCameraScanner(video, decode);
    if (!untrack(() => startOnRequest)) {
      startCamera();
    } else {
      void cameraAllowedWithoutAsking().then((granted) => { if (granted) startCamera(); });
    }
    return stop;
  });
</script>

<div class="grid w-full">
  <div class="relative mx-auto aspect-square w-full overflow-hidden rounded-md bg-black">
    <video bind:this={video} muted class="h-full w-full object-cover" aria-label={label ?? t("syncDevices.scanQr")}></video>
    {#if camera === "starting"}
      <Loading layout="fill" showLabel label={t("syncDevices.cameraStarting")} class="absolute inset-0 text-sm text-white" />
    {/if}
    <div class="pointer-events-none absolute inset-[12%] rounded-lg border-2 border-white/80"></div>
    {#if camera === "waiting"}
      <div class="absolute inset-0 grid place-items-center">
        <button
          type="button"
          class="inline-flex min-h-11 items-center gap-2 rounded-md bg-white px-4 text-sm font-medium text-black transition-colors hover:bg-white/85 active:bg-white/85"
          onclick={startCamera}
        >
          <Camera size={16} strokeWidth={1.9} aria-hidden="true" />
          {t("syncDevices.cameraAllow")}
        </button>
      </div>
    {/if}
  </div>
</div>
