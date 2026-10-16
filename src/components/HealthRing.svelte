<script lang="ts">
  import { tweened } from "svelte/motion";
  import { cubicOut } from "svelte/easing";

  // Share of services without failures, 0 to 100.
  export let value: number;
  export let label: string;

  const reduced = typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  const shown = tweened(0, { duration: reduced ? 0 : 1100, easing: cubicOut });
  // Starts empty, fills to the measured value.
  $: shown.set(value);

  const radius = 42;
  const circumference = 2 * Math.PI * radius;
  // Green is good, orange is a warning, red is bad.
  $: color = value < 60 ? "#ef4444" : value < 90 ? "#f59e0b" : "#22c55e";
</script>

<svg viewBox="0 0 100 100" class="h-full max-h-[340px] w-full max-w-[340px]" role="img" aria-label="{label}: {Math.round(value)}%">
  <circle cx="50" cy="50" r={radius} fill="none" stroke="rgb(var(--color-surface-2))" stroke-width="9" />
  <circle
    cx="50"
    cy="50"
    r={radius}
    fill="none"
    stroke={color}
    stroke-width="9"
    stroke-linecap="round"
    stroke-dasharray="{(circumference * $shown) / 100} {circumference}"
    transform="rotate(-90 50 50)"
  />
  <text x="50" y="52" text-anchor="middle" fill="rgb(var(--color-text-bright))" font-size="24" font-weight="700">{Math.round($shown)}<tspan font-size="12" dx="1">%</tspan></text>
  <text x="50" y="66" text-anchor="middle" fill="rgb(var(--color-text-muted))" font-size="8.5" font-weight="600" letter-spacing="0.8">{label.toUpperCase()}</text>
</svg>
