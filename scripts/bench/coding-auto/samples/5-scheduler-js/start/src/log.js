export function createLog(limit = 100) {
  const lines = [];
  return {
    write(line) {
      lines.push(line);
      if (lines.length > limit) lines.shift();
    },
    all: () => [...lines],
  };
}
