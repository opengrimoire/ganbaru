import type { PairingQrMatrix } from "$lib/api/sync-devices";

const MODULE_PIXELS = 8;
/** The quiet zone the QR standard asks for around a code. */
const QUIET_ZONE_MODULES = 4;

/**
 * Paints a QR code as a PNG image, dark on white.
 *
 * @param qr The modules of the code.
 * @returns The PNG bytes in base64.
 */
export function renderQrPng(qr: PairingQrMatrix): string {
  const side = (qr.width + 2 * QUIET_ZONE_MODULES) * MODULE_PIXELS;
  const canvas = document.createElement("canvas");
  canvas.width = side;
  canvas.height = side;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("Canvas is unavailable");
  context.fillStyle = "#ffffff";
  context.fillRect(0, 0, side, side);
  context.fillStyle = "#000000";
  qr.modules.forEach((enabled, index) => {
    if (!enabled) return;
    const x = (index % qr.width + QUIET_ZONE_MODULES) * MODULE_PIXELS;
    const y = (Math.floor(index / qr.width) + QUIET_ZONE_MODULES) * MODULE_PIXELS;
    context.fillRect(x, y, MODULE_PIXELS, MODULE_PIXELS);
  });
  const dataUrl = canvas.toDataURL("image/png");
  const separator = dataUrl.indexOf(",");
  if (separator < 0) throw new Error("PNG encoding failed");
  return dataUrl.slice(separator + 1);
}
