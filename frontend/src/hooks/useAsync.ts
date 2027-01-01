import { useCallback, useEffect, useRef, useState } from "react";

export interface AsyncState<T> {
  data: T | null;
  /** True while no data is available yet. */
  loading: boolean;
  /** True while re-fetching existing data. */
  refreshing: boolean;
  error: string | null;
  reload: () => Promise<T | null>;
  setData: (updater: (prev: T | null) => T | null) => void;
}

function message(e: unknown): string {
  return e instanceof Error ? e.message : typeof e === "string" ? e : String(e);
}

/**
 * Runs an async loader whenever `deps` change. The loader is always read through a ref,
 * so `reload()` uses the latest closure without re-triggering on identity changes.
 */
export function useAsync<T>(fn: () => Promise<T>, deps: ReadonlyArray<unknown>): AsyncState<T> {
  const fnRef = useRef(fn);
  fnRef.current = fn;
  const seq = useRef(0);
  const [data, setData] = useState<T | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(async (): Promise<T | null> => {
    const id = ++seq.current;
    setLoading(true);
    setError(null);
    try {
      const value = await fnRef.current();
      if (id === seq.current) {
        setData(value);
        setLoading(false);
      }
      return value;
    } catch (e) {
      if (id === seq.current) {
        setLoading(false);
        setError(message(e));
      }
      return null;
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void reload();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);

  return {
    data,
    loading,
    refreshing: loading && data !== null,
    error,
    reload,
    setData: (updater) => setData((prev) => updater(prev)),
  };
}
