// A file that exists only as long as its Worker, for playing without saving. It
// does what the Host needs of a file that the browser keeps for it.
export class MemoryFile {
  #bytes = new Uint8Array(0); #size = 0;

  getSize() { return this.#size; }

  read(to, {at}) {
    const part = this.#bytes.subarray(Math.min(at, this.#size), Math.min(at + to.length, this.#size));
    to.set(part);
    return part.length;
  }

  write(from, {at}) {
    const end = at + from.length;
    if (end > this.#bytes.length) {
      const larger = new Uint8Array(Math.max(end, 2 * this.#bytes.length));
      larger.set(this.#bytes);
      this.#bytes = larger;
    }
    this.#bytes.set(from, at);
    this.#size = Math.max(this.#size, end);
    return from.length;
  }

  truncate(size) {
    // What lies beyond the end reads as zero if the file grows over it again.
    if (size < this.#size) this.#bytes.fill(0, size, this.#size);
    else this.write(new Uint8Array(0), {at: size});
    this.#size = size;
  }

  flush() {}
  close() {}
}
