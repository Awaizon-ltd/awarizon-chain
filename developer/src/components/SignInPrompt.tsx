'use client'

import { useState } from 'react'
import { Rocket, Inbox, Coins } from 'lucide-react'
import Button from './ui/Button'
import ConnectModal from './wallet/ConnectModal'

// Shown wherever the console needs a signed-in developer.
export default function SignInPrompt() {
  const [open, setOpen] = useState(false)
  return (
    <div className="glass max-w-2xl mx-auto mt-6 p-8 sm:p-10 text-center">
      <div className="mx-auto w-14 h-14 rounded-2xl bg-black flex items-center justify-center p-2.5 mb-5">
        <img src="/logo.png" alt="" className="w-full h-full object-contain" />
      </div>
      <h2 className="text-2xl font-semibold text-dev-text">Welcome to Awarizon Console</h2>
      <p className="text-dev-muted text-sm mt-2 max-w-md mx-auto">
        Publish your app and send it straight to the people who'll love it —
        right into their wallet inbox.
      </p>
      <div className="mt-6">
        <Button size="lg" onClick={() => setOpen(true)}>Sign in to get started</Button>
      </div>
      <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 mt-8 text-left">
        {[
          { icon: Rocket, title: 'Publish', text: 'Add your app with a name, icon and description.' },
          { icon: Inbox, title: 'Reach people', text: 'Send it to the audience you choose.' },
          { icon: Coins, title: 'Grow', text: 'People are rewarded for trying your app.' },
        ].map(({ icon: Icon, title, text }) => (
          <div key={title} className="rounded-xl bg-dev-surface2 p-4">
            <Icon className="w-5 h-5 text-yellow-400 mb-2" />
            <p className="text-sm font-semibold text-dev-text">{title}</p>
            <p className="text-xs text-dev-muted mt-0.5">{text}</p>
          </div>
        ))}
      </div>
      <ConnectModal open={open} onClose={() => setOpen(false)} />
    </div>
  )
}
