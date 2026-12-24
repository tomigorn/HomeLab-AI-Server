// A minimal in-memory job queue: first in, first out.
export class Queue {
  constructor() {
    this.jobs = [];
  }

  add(name, run) {
    if (typeof run !== "function") throw new TypeError("run must be a funtion");
    this.jobs.push({ name, run });
    return this.jobs.length;
  }

  async next() {
    const job = this.jobs.shift();
    return job ? job.run() : undefined;
  }
}
