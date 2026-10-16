// Dictionary keys of the notes panel of each page. A page with no entry here
// has no notes and no Notes button.
export interface PageNotes {
  what: string;
  steps: string[];
  know: string;
}

export const NOTES: Record<string, PageNotes> = {
  services: {
    what: "notes.services.what",
    steps: ["notes.services.s1", "notes.services.s2", "notes.services.s3"],
    know: "notes.services.know",
  },
  logs: {
    what: "notes.logs.what",
    steps: ["notes.logs.s1", "notes.logs.s2", "notes.logs.s3"],
    know: "notes.logs.know",
  },
  optimization: {
    what: "notes.optimization.what",
    steps: ["notes.optimization.s1", "notes.optimization.s2", "notes.optimization.s3"],
    know: "notes.optimization.know",
  },
  boot: {
    what: "notes.boot.what",
    steps: ["notes.boot.s1", "notes.boot.s2", "notes.boot.s3"],
    know: "notes.boot.know",
  },
  timers: {
    what: "notes.timers.what",
    steps: ["notes.timers.s1", "notes.timers.s2", "notes.timers.s3"],
    know: "notes.timers.know",
  },
};
