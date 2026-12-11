import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'

const YEAR = new Date().getFullYear()

const EXPLORE = [
  { label: 'Home', path: '/' },
  { label: 'Blocks', path: '/blocks' },
  { label: 'Tokens', path: '/tokens' },
  { label: 'NFTs', path: '/nfts' },
]

const NETWORK = [
  { label: 'Validators', path: '/validators' },
  { label: 'App Campaigns', path: '/campaigns' },
]

const EXTERNAL = [
  { label: 'RizArt Marketplace', href: 'https://rizart.xyz' },
  { label: 'Developer Portal', href: 'https://developer.awarizon.com' },
]

function FooterColumn({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-2.5">
      <span className="text-awz-muted text-xs font-sans">{title}</span>
      {children}
    </div>
  )
}

export function Footer() {
  return (
    <footer className="border-t border-awz-border bg-awz-surface mt-auto">
      <div className="max-w-[1480px] mx-auto px-4 sm:px-6 py-8">
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-8">

          <div className="col-span-2 sm:col-span-1 flex flex-col gap-2.5">
            <div className="flex items-center gap-2">
              <img src="/logo.png" alt="Awarizon" className="h-5 w-5 object-contain" />
              <span className="font-extrabold text-sm text-awz-text">RIZ<span className="text-awz-gold">SCAN</span></span>
            </div>
            <p className="text-awz-muted text-xs font-sans leading-relaxed max-w-xs">
              The explorer for Awarizon — the network where apps reach wallets directly, and people are rewarded for using them.
            </p>
          </div>

          <FooterColumn title="Explore">
            {EXPLORE.map((item) => (
              <Link key={item.path} to={item.path} className="text-awz-muted text-xs font-sans hover:text-awz-gold transition-colors w-fit">
                {item.label}
              </Link>
            ))}
          </FooterColumn>

          <FooterColumn title="Network">
            {NETWORK.map((item) => (
              <Link key={item.path} to={item.path} className="text-awz-muted text-xs font-sans hover:text-awz-gold transition-colors w-fit">
                {item.label}
              </Link>
            ))}
          </FooterColumn>

          <FooterColumn title="Resources">
            {EXTERNAL.map((item) => (
              <a
                key={item.href}
                href={item.href}
                target="_blank"
                rel="noopener noreferrer"
                className="text-awz-muted text-xs font-sans hover:text-awz-gold transition-colors w-fit"
              >
                {item.label} ↗
              </a>
            ))}
          </FooterColumn>

        </div>

        <div className="mt-8 pt-5 border-t border-awz-border/60 flex flex-col sm:flex-row items-center justify-between gap-2">
          <span className="text-awz-muted/50 text-xs font-sans">© {YEAR} Awarizon. All rights reserved.</span>
          <span className="text-awz-muted/40 text-xs font-sans">Awarizon Network Explorer</span>
        </div>
      </div>
    </footer>
  )
}
