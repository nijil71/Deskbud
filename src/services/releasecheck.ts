import { isNewer, parseVersion } from "../shared/version.ts";
import {
  UPDATE_CHECK_INTERVAL_MS,
  UPDATE_CHECK_RETRY_MS,
  UPDATE_REPOSITORY,
  UPDATE_REQUEST_TIMEOUT_MS,
  UPDATE_VERSION_PREFIX,
} from "./update.constants.ts";

export interface RemoteUpdate {
  version: string;
  current: string;
  url: string;
}

export interface ReleaseCheckResult {
  update: RemoteUpdate | null;
  error: string | null;
}

interface ReleaseCheckerOptions {
  getCurrentVersion: () => Promise<string>;
  fetchRelease?: typeof fetch;
  now?: () => number;
}

/** Keep a failed request distinct from a successful check with no newer release. */
export class ReleaseChecker {
  private readonly getCurrentVersion: () => Promise<string>;
  private readonly fetchRelease: typeof fetch;
  private readonly now: () => number;
  private nextCheckAt = 0;
  private result: ReleaseCheckResult = { update: null, error: null };
  private pending: Promise<ReleaseCheckResult> | null = null;

  constructor(options: ReleaseCheckerOptions) {
    this.getCurrentVersion = options.getCurrentVersion;
    this.fetchRelease = options.fetchRelease ?? fetch;
    this.now = options.now ?? Date.now;
  }

  async check(force: boolean): Promise<ReleaseCheckResult> {
    if (this.pending) return this.pending;
    if (!force && this.now() < this.nextCheckAt) return this.result;
    this.pending = this.request();
    try {
      return await this.pending;
    } finally {
      this.pending = null;
    }
  }

  private async request(): Promise<ReleaseCheckResult> {
    try {
      const response = await this.fetchRelease(`https://api.github.com/repos/${UPDATE_REPOSITORY}/releases/latest`, {
        headers: { Accept: "application/vnd.github+json" },
        signal: AbortSignal.timeout(UPDATE_REQUEST_TIMEOUT_MS),
      });
      if (response.status === 404) {
        this.result = { update: null, error: null };
        this.nextCheckAt = this.now() + UPDATE_CHECK_INTERVAL_MS;
        return this.result;
      }
      if (!response.ok) throw new Error(`GitHub returned HTTP ${response.status}`);
      const release: unknown = await response.json();
      if (typeof release !== "object" || release === null || !("tag_name" in release) || typeof release.tag_name !== "string") {
        throw new Error("GitHub returned an unreadable release");
      }
      const version = release.tag_name.replace(UPDATE_VERSION_PREFIX, "");
      if (!parseVersion(version)) throw new Error("GitHub returned an invalid version");
      const current = await this.getCurrentVersion();
      const update = isNewer(version, current)
        ? { version, current, url: `https://github.com/${UPDATE_REPOSITORY}/releases/tag/${encodeURIComponent(release.tag_name)}` }
        : null;
      this.result = { update, error: null };
      this.nextCheckAt = this.now() + UPDATE_CHECK_INTERVAL_MS;
    } catch (error: unknown) {
      this.result = { update: this.result.update, error: error instanceof Error ? error.message : String(error) };
      this.nextCheckAt = this.now() + UPDATE_CHECK_RETRY_MS;
    }
    return this.result;
  }
}

interface PreparedInstallOptions {
  manual: boolean;
  readPreferences: () => Promise<{ auto: boolean }>;
  flushBeforeQuit: () => Promise<void>;
  install: () => Promise<void>;
}

/** Settings may change after download or while saving the session. Manual installs remain available. */
export async function installPreparedUpdate(options: PreparedInstallOptions): Promise<boolean> {
  if (!options.manual && !(await options.readPreferences()).auto) return false;
  await options.flushBeforeQuit();
  if (!options.manual && !(await options.readPreferences()).auto) return false;
  await options.install();
  return true;
}
