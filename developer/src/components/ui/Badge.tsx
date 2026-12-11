interface BadgeProps {
  label: string
  variant?: 'default' | 'success' |
    'warning' | 'error' | 'yellow'
}

// Friendly status chips. Raw chain event names (e.g. "created") are
// mapped to plain words so nothing technical leaks into the UI.
const FRIENDLY: Record<string, string> = {
  created: 'Live',
  active: 'Live',
  Active: 'Live',
  live: 'Live',
  paused: 'Paused',
  expired: 'Ended',
  Expired: 'Ended',
  completed: 'Completed',
  cancelled: 'Stopped',
  delivered: 'Sent',
}

export default function Badge({
  label, variant = 'default'
}: BadgeProps) {
  const variants = {
    default: 'bg-dev-surface2 text-dev-muted border border-dev-border',
    success: 'bg-emerald-500/10 text-emerald-700 dark:text-emerald-400 border border-emerald-500/20',
    warning: 'bg-amber-500/10 text-amber-700 dark:text-amber-400 border border-amber-500/20',
    error: 'bg-red-500/10 text-red-700 dark:text-red-400 border border-red-500/20',
    yellow: 'bg-yellow-400/10 text-yellow-400 border border-yellow-400/20',
  }
  const text = FRIENDLY[label] ?? label
  return (
    <span className={`
      inline-flex items-center gap-1 text-xs font-medium px-2.5 py-0.5
      rounded-full whitespace-nowrap ${variants[variant]}
    `}>
      {text}
    </span>
  )
}
