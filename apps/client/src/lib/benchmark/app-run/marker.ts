/** Global the native marker plugin defines only in processes started for a measured app run. */
interface AppRunMarkerWindow {
  __GANBARU_BENCHMARK_APP_RUN__?: unknown;
}

/**
 * Whether this process was started for a measured app run. A normal launch never defines the
 * marker, so it never loads the driver; the native claim still checks every gate.
 */
export function appRunRequested(): boolean {
  if (typeof window === "undefined") return false;
  return (window as Window & AppRunMarkerWindow).__GANBARU_BENCHMARK_APP_RUN__ === true;
}
