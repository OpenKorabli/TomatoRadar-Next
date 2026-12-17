import { invoke } from '@tauri-apps/api/core';

/** The three fixed feedback destinations shown on the About page. */
export type FeedbackSite = 'issues' | 'discord' | 'qq';

export const FEEDBACK_SITES: readonly FeedbackSite[] = [
  'issues',
  'discord',
  'qq',
];

/**
 * Fixed external pages. The native side owns the same allowlist; the
 * interface never sends a URL and only names one of these three sites.
 */
export const FEEDBACK_URLS: Readonly<Record<FeedbackSite, string>> = {
  issues: 'https://github.com/OpenKorabli/TomatoRadar-Next/issues',
  discord: 'https://discord.gg/5TudfUyQZV',
  qq: 'https://qm.qq.com/q/c8HD2Aw1Wg',
};

/** The two fixed project/origin links shown on the About page. */
export type AboutLink = 'repo' | 'aperadar';

export const ABOUT_LINKS: readonly AboutLink[] = ['repo', 'aperadar'];

export const ABOUT_LINK_URLS: Readonly<Record<AboutLink, string>> = {
  repo: 'https://github.com/OpenKorabli/TomatoRadar-Next',
  aperadar: 'https://lxdev.org/aperadar/',
};

/**
 * Opens one fixed feedback destination in the default browser.
 *
 * Rejects anything outside the fixed site names before any IPC call, so a
 * caller-controlled URL cannot reach the native side.
 */
export function openFeedback(site: FeedbackSite): Promise<void> {
  if (!FEEDBACK_SITES.includes(site)) {
    return Promise.reject(new Error('invalid feedback site'));
  }
  return invoke<void>('open_feedback_link', { site });
}

/**
 * Opens one fixed project/origin link in the default browser.
 *
 * Rejects anything outside the fixed link names before any IPC call.
 */
export function openAboutLink(link: AboutLink): Promise<void> {
  if (!ABOUT_LINKS.includes(link)) {
    return Promise.reject(new Error('invalid about link'));
  }
  return invoke<void>('open_about_link', { link });
}
