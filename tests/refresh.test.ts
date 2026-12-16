import { expect, it, vi } from 'vitest';
import { RefreshCoordinator } from '../src/lib/refresh';
function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}
it('coalesces concurrent refreshes', async () => {
  const gate = new RefreshCoordinator<number>(),
    d = deferred<number>(),
    read = vi.fn(() => d.promise),
    publish = vi.fn();
  const a = gate.run(read, publish),
    b = gate.run(read, publish);
  expect(a).toBe(b);
  d.resolve(1);
  await a;
  expect(read).toHaveBeenCalledOnce();
  expect(publish).toHaveBeenCalledWith(1);
});
it('discards pre-mutation responses and lets a fresh refresh start immediately', async () => {
  const gate = new RefreshCoordinator<number>(),
    old = deferred<number>(),
    fresh = deferred<number>(),
    publish = vi.fn();
  const a = gate.run(() => old.promise, publish);
  gate.invalidate();
  const b = gate.run(() => fresh.promise, publish);
  old.resolve(1);
  await a;
  expect(gate.run(() => Promise.resolve(3), publish)).toBe(b);
  fresh.resolve(2);
  await b;
  expect(publish.mock.calls).toEqual([[2]]);
});
it('can retry a rejected refresh and ignores a response after disposal', async () => {
  const gate = new RefreshCoordinator<number>(),
    publish = vi.fn();
  await expect(gate.run(() => Promise.reject(Error('read failed')), publish)).rejects.toThrow(
    'read failed',
  );
  const d = deferred<number>(),
    p = gate.run(() => d.promise, publish);
  gate.invalidate();
  d.resolve(1);
  await p;
  expect(publish).not.toHaveBeenCalled();
  await gate.run(() => Promise.resolve(2), publish);
  expect(publish).toHaveBeenCalledWith(2);
});
