import { describe, expect, it } from "vitest";
import { memorySeriesPoints } from "./memory-series";

describe("memorySeriesPoints", () => {
  it("sums the processes of each part and keeps the reported total", () => {
    const points = memorySeriesPoints([
      { t: 0, totalMb: 300, processes: [{ name: "Backend", mb: 90 }, { name: "Frontend", mb: 200 }] },
      {
        t: 5000,
        totalMb: 330,
        processes: [
          { name: "Backend", mb: 95 },
          { name: "Frontend", mb: 200 },
          { name: "WebView2 #1", mb: 15 },
          { name: "WebKitNetworkProcess", mb: 20 },
        ],
      },
    ]);

    expect(points).toEqual([
      { t: 0, mb: { Backend: 90, Frontend: 200, Network: 0, Total: 300 } },
      { t: 5000, mb: { Backend: 95, Frontend: 215, Network: 20, Total: 330 } },
    ]);
  });
});
