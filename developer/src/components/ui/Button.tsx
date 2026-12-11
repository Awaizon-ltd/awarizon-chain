interface ButtonProps {
  children: React.ReactNode
  onClick?: () => void
  disabled?: boolean
  loading?: boolean
  variant?: 'primary' | 'secondary' | 'danger' | 'ghost'
  size?: 'sm' | 'md' | 'lg'
  fullWidth?: boolean
  className?: string
}

export default function Button({
  children, onClick, disabled, loading,
  variant = 'primary', size = 'md',
  fullWidth, className = '',
}: ButtonProps) {
  const variants = {
    primary: `bg-dev-lime hover:brightness-95 active:brightness-90
      text-dev-ink font-semibold shadow-yellow`,
    secondary: `bg-dev-surface hover:bg-dev-surface2
      text-dev-text border border-dev-border`,
    danger: `bg-red-500/10 hover:bg-red-500/20
      text-red-600 dark:text-red-400 border border-red-500/30`,
    ghost: `text-yellow-400 hover:bg-yellow-400/10`,
  }
  const sizes = {
    sm: 'text-sm px-3 py-1.5 rounded-full',
    md: 'text-sm px-5 py-2.5 rounded-full',
    lg: 'text-base px-6 py-3 rounded-full',
  }

  return (
    <button
      onClick={onClick}
      disabled={disabled || loading}
      className={`
        inline-flex items-center justify-center
        gap-2 font-semibold transition-all whitespace-nowrap
        disabled:opacity-40 disabled:cursor-not-allowed
        ${variants[variant]} ${sizes[size]}
        ${fullWidth ? 'w-full' : ''}
        ${className}
      `}
    >
      {loading && (
        <svg className="animate-spin w-4 h-4"
          fill="none" viewBox="0 0 24 24">
          <circle className="opacity-25"
            cx="12" cy="12" r="10"
            stroke="currentColor" strokeWidth="4"/>
          <path className="opacity-75"
            fill="currentColor"
            d="M4 12a8 8 0 018-8v8H4z"/>
        </svg>
      )}
      {children}
    </button>
  )
}
