/** Coalesce reads within one generation; mutations invalidate older responses. */
export class RefreshCoordinator<T> {
  private epoch = 0;
  private pending?: { epoch: number; promise: Promise<void> };
  invalidate() {
    this.epoch++;
  }
  run(read: () => Promise<T>, publish: (value: T) => void): Promise<void> {
    const epoch = this.epoch;
    if (this.pending?.epoch === epoch) return this.pending.promise;
    const promise = Promise.resolve()
      .then(read)
      .then((value) => {
        if (this.epoch === epoch) publish(value);
      })
      .finally(() => {
        if (this.pending?.promise === promise) this.pending = undefined;
      });
    this.pending = { epoch, promise };
    return promise;
  }
}
