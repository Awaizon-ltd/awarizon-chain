'use client'

import { useEffect, useState } from 'react'
import { createPortal } from 'react-dom'
import { X } from 'lucide-react'
import { isAwarizonAvailable } from 'awarizon.js'
import { useWalletStore } from '../../store/walletStore'

interface Props {
  open: boolean
  onClose: () => void
}

function GridIcon() {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none">
      <rect x="3" y="3" width="8" height="8" rx="2" fill="white" />
      <rect x="13" y="3" width="8" height="8" rx="2" fill="white" />
      <rect x="3" y="13" width="8" height="8" rx="2" fill="white" />
      <rect x="13" y="13" width="8" height="8" rx="2" fill="white" />
    </svg>
  )
}

function AwarizonWalletOption({
  onConnect,
  connecting,
}: {
  onConnect: () => void
  connecting: boolean
}) {
  const [available, setAvailable] = useState(false)

  useEffect(() => {
    setAvailable(isAwarizonAvailable())
  }, [])

  return (
    <div className="space-y-3">
      <button
        onClick={onConnect}
        disabled={!available || connecting}
        className="w-full flex items-center justify-center gap-3 py-3 px-4 rounded-full transition-all
          disabled:opacity-50 disabled:cursor-not-allowed
          bg-dev-lime text-dev-ink hover:brightness-95
          text-sm font-semibold"
      >
        <span className="w-6 h-6 rounded-md bg-black p-0.5 flex-shrink-0"><img src="/logo.png" alt="" className="w-full h-full object-contain" /></span>
        {connecting
          ? 'Connecting...'
          : available
            ? 'Continue with Awarizon Wallet'
            : 'Awarizon Wallet not installed'
        }
      </button>

      {!available && (
        <p className="text-xs text-dev-faint text-center">
          Don't have it yet? Install the Awarizon Wallet, then come back here.
        </p>
      )}
    </div>
  )
}

export default function ConnectModal({
  open, onClose
}: Props) {
  const { connectAwarizon, connectExtension,
          connecting, error } = useWalletStore()

  if (!open) return null

  const handleAwarizon = async () => {
    await connectAwarizon()
    if (!useWalletStore.getState().error) onClose()
  }

  const handleExtension = async () => {
    await connectExtension()
    if (!useWalletStore.getState().error) onClose()
  }

  // Portaled to <body> — Header uses backdrop-blur, which creates a new
  // containing block for `position: fixed` descendants, so a nested
  // fixed-inset modal would center against the 64px header bar instead
  // of the viewport if rendered in place.
  return createPortal((
    <div className="fixed inset-0 z-50
      flex items-center justify-center p-4"
      onClick={onClose}>
      <div className="absolute inset-0
        bg-black/50 backdrop-blur-sm" />

      <div
        className="relative glass rounded-2xl
          w-full max-w-sm p-6 z-10"
        onClick={e => e.stopPropagation()}
      >
        <div className="flex items-start
          justify-between gap-4 mb-6">
          <div>
            <h2 className="font-semibold text-xl">
              Sign in
            </h2>
            <p className="text-sm text-dev-muted mt-1">
              Your Awarizon wallet is your developer account. No passwords, no forms.
            </p>
          </div>
          <button onClick={onClose}
            className="text-dev-muted hover:text-dev-text">
            <X className="w-5 h-5" />
          </button>
        </div>

        <div className="space-y-3">

          <AwarizonWalletOption onConnect={handleAwarizon} connecting={connecting} />
          <div className="flex items-center gap-3 py-1 text-xs text-dev-faint">
            <span className="h-px flex-1 bg-dev-border" /> or <span className="h-px flex-1 bg-dev-border" />
          </div>
          <button
            onClick={handleExtension}
            disabled={connecting}
            className="w-full flex items-center gap-4 p-4 rounded-xl border border-dev-border
              hover:border-yellow-400 hover:bg-dev-surface2 transition-all"
          >
            <div className="w-10 h-10 rounded-xl bg-[#E6007A] flex items-center justify-center flex-shrink-0">
              <GridIcon />
            </div>
            <div className="text-left">
              <p className="font-semibold text-sm">Other browser wallets</p>
              <p className="text-dev-muted text-xs">Use a wallet extension you already have</p>
            </div>
          </button>
        </div>

        {error && (
          <p className="text-red-600 dark:text-red-400 text-sm
            text-center mt-3">
            {error}
          </p>
        )}
      </div>
    </div>
  ), document.body)
}
