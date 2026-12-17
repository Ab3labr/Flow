import type { Track } from "../services/types";

/**
 * Compact-bar media gate.
 *
 * Rust still owns which SMTC session is displayed: native music apps win while
 * several are playing, and transport commands always target the displayed
 * session. This only decides whether that displayed session may appear in the
 * compact bar.
 *
 * - Native music apps: always eligible (existing behaviour).
 * - Browsers: eligible only when the person turns on browser media. Keeping
 *   this out of the default path means a Chrome/Edge tab never replaces the
 *   bar for people who did not ask for it.
 * - Other apps (VLC and friends): never eligible, as before.
 */
export function compactMediaEligible(
  track: Pick<Track, "isMusicApp" | "isBrowser"> | null | undefined,
  browserMediaEnabled: boolean,
): boolean {
  if (!track) return false;
  if (track.isBrowser) return browserMediaEnabled;
  return track.isMusicApp;
}
