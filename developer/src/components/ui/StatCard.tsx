import type { LucideIcon } from 'lucide-react'
import { Info } from 'lucide-react'

interface StatCardProps {
  label: string
  value: string | number
  sub?: string
  accent?: boolean
  icon?: LucideIcon
  tooltip?: string
}

export default function StatCard({
  label, value, sub, accent, icon: Icon, tooltip
}: StatCardProps) {
  return (
    <div className="glass p-5">
      <div className="flex items-start justify-between gap-2 mb-3">
        <p className="text-dev-muted text-sm font-medium flex items-center gap-1.5">
          {label}
          {tooltip && (
            <span className="group relative inline-flex">
              <Info className="w-3.5 h-3.5 text-dev-faint cursor-help" />
              <span className="absolute bottom-6 left-1/2 -translate-x-1/2 w-56
                bg-dev-surface border border-dev-border rounded-lg px-3 py-2
                text-xs font-normal text-dev-text leading-snug shadow-lg
                opacity-0 group-hover:opacity-100 pointer-events-none
                transition-opacity z-30">
                {tooltip}
              </span>
            </span>
          )}
        </p>
        {Icon && (
          <span className={`w-9 h-9 rounded-xl flex items-center justify-center flex-shrink-0 ${
            accent ? 'bg-dev-lime text-dev-ink' : 'bg-dev-surface2 text-dev-muted'
          }`}>
            <Icon className="w-[18px] h-[18px]" />
          </span>
        )}
      </div>
      <p className="text-2xl font-bold text-dev-text break-words">
        {value}
      </p>
      {sub && (
        <p className="text-dev-faint text-xs mt-1">
          {sub}
        </p>
      )}
    </div>
  )
}
