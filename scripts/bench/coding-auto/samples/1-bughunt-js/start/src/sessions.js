import { Lru } from "./lru.js";
import { seconds } from "./clock.js";

// Sessions live for `ttl` seconds after they were saved.
export class Sessions {
  constructor({ max = 100, ttl = 60, now = Date.now } = {}) {
    this.ttl = ttl;
    this.now = now;
    this.cache = new Lru(max);
  }

  save(id, data) {
    this.cache.set(id, { data, until: seconds(this.now()) + this.ttl });
  }

  load(id) {
    const s = this.cache.get(id);
    if (!s) return null;
    if (seconds(this.now()) > s.until) {
      this.cache.delete(id);
      return null;
    }
    return s.data;
  }

  count() {
    return this.cache.size;
  }
}
