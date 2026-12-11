import type { ReactNode } from 'react'

export default function PageHeader({ title, subtitle, action, back }: {
  title: ReactNode
  subtitle?: ReactNode
  action?: ReactNode
  back?: ReactNode
}) {
  return (
    <div className="flex flex-col gap-3">
      {back}
      <div className="flex flex-col sm:flex-row sm:items-end sm:justify-between gap-4">
        <div className="min-w-0">
          <h1 className="text-[28px] leading-tight font-semibold text-dev-text">{title}</h1>
          {subtitle && <p className="text-dev-muted text-sm mt-1.5 max-w-2xl">{subtitle}</p>}
        </div>
        {action && <div className="flex-shrink-0">{action}</div>}
      </div>
    </div>
  )
}
