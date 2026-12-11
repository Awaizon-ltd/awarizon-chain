'use client'

import { useRef, useState, type ReactNode } from 'react'
import { ImagePlus, Film, X, Globe, Smartphone, Apple, ChevronDown, Inbox, BadgeCheck } from 'lucide-react'
import { useWalletStore } from '../../store/walletStore'
import Button from '../ui/Button'
import { APP_CATEGORIES, APP_PLATFORMS, AGE_RATINGS, categoryLabel } from '../../constants'
import { uploadImage, uploadVideo } from '../../lib/cloudinary'
import { saveManifest } from '../../lib/manifestApi'

interface Props {
  onRegistered: (manifestHash: string) => void
  onCancel?: () => void
}

const MAX_SCREENSHOTS = 5

const PLATFORM_META: Record<string, { label: string; icon: typeof Globe }> = {
  web: { label: 'Website', icon: Globe },
  android: { label: 'Android', icon: Smartphone },
  ios: { label: 'iPhone', icon: Apple },
}

const AGE_LABELS: Record<string, string> = {
  '3+': 'Everyone',
  '7+': 'Ages 7 and up',
  '13+': 'Teens (13+)',
  '16+': 'Ages 16 and up',
  '18+': 'Adults only (18+)',
}

const LANGUAGES = [
  ['en', 'English'], ['fr', 'French'], ['es', 'Spanish'], ['pt', 'Portuguese'],
  ['de', 'German'], ['ar', 'Arabic'], ['hi', 'Hindi'], ['zh', 'Chinese'],
  ['ja', 'Japanese'], ['sw', 'Swahili'], ['yo', 'Yoruba'], ['ha', 'Hausa'],
]

function Section({ title, subtitle, children }: { title: string; subtitle?: string; children: ReactNode }) {
  return (
    <section className="glass p-5 sm:p-6 space-y-5">
      <div>
        <h2 className="text-base font-semibold text-dev-text">{title}</h2>
        {subtitle && <p className="text-sm text-dev-muted mt-0.5">{subtitle}</p>}
      </div>
      {children}
    </section>
  )
}

function Field({ label, hint, count, children }: { label: string; hint?: string; count?: string; children: ReactNode }) {
  return (
    <div>
      <div className="flex items-baseline justify-between mb-1.5">
        <label className="text-sm font-medium text-dev-text">{label}</label>
        {count && <span className="text-xs text-dev-faint">{count}</span>}
      </div>
      {children}
      {hint && <p className="text-xs text-dev-muted mt-1.5">{hint}</p>}
    </div>
  )
}

// How the app will look as a preview card in someone's wallet inbox.
function InboxPreview({ name, short, icon, banner, category, developerName }: {
  name: string; short: string; icon: string | null; banner: string | null; category: string; developerName: string
}) {
  return (
    <div className="glass overflow-hidden">
      <div className="px-5 py-3 border-b border-dev-border flex items-center gap-2 text-sm text-dev-muted">
        <Inbox className="w-4 h-4" /> Inbox preview
      </div>
      <div className="p-4">
        <div className="rounded-2xl border border-dev-border bg-dev-bg overflow-hidden">
          <div className="aspect-[2/1] bg-dev-surface2 flex items-center justify-center">
            {banner
              ? <img src={banner} alt="" className="w-full h-full object-cover" />
              : <ImagePlus className="w-6 h-6 text-dev-faint" />}
          </div>
          <div className="p-4 flex gap-3">
            <span className="w-12 h-12 rounded-xl overflow-hidden bg-dev-surface2 border border-dev-border flex-shrink-0 flex items-center justify-center">
              {icon ? <img src={icon} alt="" className="w-full h-full object-cover" /> : <ImagePlus className="w-5 h-5 text-dev-faint" />}
            </span>
            <div className="min-w-0 flex-1">
              <p className="font-semibold text-dev-text truncate">{name || 'Your app name'}</p>
              <p className="text-xs text-dev-muted flex items-center gap-1 truncate">
                {developerName || 'Your name'} <BadgeCheck className="w-3.5 h-3.5 text-yellow-400 flex-shrink-0" />
              </p>
              <p className="text-xs text-dev-faint mt-0.5">{categoryLabel(category)}</p>
            </div>
          </div>
          <p className="px-4 pb-3 text-sm text-dev-muted line-clamp-2">
            {short || 'A one-line description people see first.'}
          </p>
          <div className="px-4 pb-4 flex gap-2">
            <span className="flex-1 text-center py-2 rounded-full bg-dev-lime text-dev-ink text-sm font-semibold">Open</span>
            <span className="flex-1 text-center py-2 rounded-full border border-dev-border text-sm text-dev-muted">Not now</span>
          </div>
        </div>
      </div>
    </div>
  )
}

// Media goes to Cloudinary, the listing to the portal's manifest store,
// and the resulting URL is published on-chain with the category.
export default function RegisterAppForm({ onRegistered, onCancel }: Props) {
  const { signer, address, name: walletName } = useWalletStore()
  const iconInputRef = useRef<HTMLInputElement>(null)
  const bannerInputRef = useRef<HTMLInputElement>(null)
  const screenshotsInputRef = useRef<HTMLInputElement>(null)
  const videoInputRef = useRef<HTMLInputElement>(null)

  const [iconFile, setIconFile] = useState<File | null>(null)
  const [iconPreview, setIconPreview] = useState<string | null>(null)
  const [bannerFile, setBannerFile] = useState<File | null>(null)
  const [bannerPreview, setBannerPreview] = useState<string | null>(null)
  const [screenshotFiles, setScreenshotFiles] = useState<File[]>([])
  const [screenshotPreviews, setScreenshotPreviews] = useState<string[]>([])
  const [videoFile, setVideoFile] = useState<File | null>(null)

  const [name, setName] = useState('')
  const [shortDescription, setShortDescription] = useState('')
  const [description, setDescription] = useState('')
  const [category, setCategory] = useState(APP_CATEGORIES[0])
  const [developerName, setDeveloperName] = useState(walletName ?? '')

  const [url, setUrl] = useState('')
  const [platforms, setPlatforms] = useState<string[]>(['web'])

  const [showMore, setShowMore] = useState(false)
  const [version, setVersion] = useState('1.0.0')
  const [tagsInput, setTagsInput] = useState('')
  const [language, setLanguage] = useState('en')
  const [ageRating, setAgeRating] = useState(AGE_RATINGS[0])

  const [step, setStep] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const submitting = step !== null

  const pickIcon = (file: File | undefined) => {
    if (!file) return
    setIconFile(file)
    setIconPreview(URL.createObjectURL(file))
  }

  const pickBanner = (file: File | undefined) => {
    if (!file) return
    setBannerFile(file)
    setBannerPreview(URL.createObjectURL(file))
  }

  const pickScreenshots = (files: FileList | null) => {
    if (!files) return
    const picked = Array.from(files).slice(0, MAX_SCREENSHOTS - screenshotFiles.length)
    setScreenshotFiles(prev => [...prev, ...picked])
    setScreenshotPreviews(prev => [...prev, ...picked.map(f => URL.createObjectURL(f))])
  }

  const removeScreenshot = (i: number) => {
    setScreenshotFiles(prev => prev.filter((_, idx) => idx !== i))
    setScreenshotPreviews(prev => prev.filter((_, idx) => idx !== i))
  }

  const togglePlatform = (p: string) =>
    setPlatforms(prev => prev.includes(p) ? prev.filter(x => x !== p) : [...prev, p])

  const missing = [
    !iconFile && 'an icon',
    !name.trim() && 'a name',
    !shortDescription.trim() && 'a short description',
    !description.trim() && 'a full description',
    !url.trim() && 'a link',
    platforms.length === 0 && 'where it works',
    !developerName.trim() && 'your developer name',
  ].filter(Boolean) as string[]
  const valid = missing.length === 0 && !!address

  const handleRegister = async () => {
    if (!signer || !address || !valid) return
    setError(null)
    try {
      setStep('Uploading images…')
      const iconUrl = await uploadImage(iconFile!)
      const bannerUrl = bannerFile ? await uploadImage(bannerFile) : undefined
      const screenshotUrls = screenshotFiles.length
        ? await Promise.all(screenshotFiles.map(uploadImage))
        : undefined
      const previewVideoUrl = videoFile ? await uploadVideo(videoFile) : undefined

      setStep('Saving your listing…')
      const tags = tagsInput.split(',').map(t => t.trim()).filter(Boolean)
      const { url: metadataUri } = await saveManifest({
        name: name.trim(),
        description: description.trim(),
        shortDescription: shortDescription.trim(),
        category,
        developer: address,
        developerName: developerName.trim(),
        media: { icon: iconUrl, banner: bannerUrl, screenshots: screenshotUrls, previewVideo: previewVideoUrl },
        app: { url: url.trim(), platform: platforms },
        metadata: { version: version.trim() || '1.0.0', tags, language, ageRating },
      })

      setStep('Publishing — approve in your wallet…')
      const res = await signer.apps.register({ category, metadataUri })
      onRegistered(res.manifestHash)
    } catch (err: any) {
      setError(err.message ?? "Couldn't publish your app. Please try again.")
    } finally {
      setStep(null)
    }
  }

  return (
    <div className="grid grid-cols-1 lg:grid-cols-[1fr_320px] gap-6 items-start">
      <div className="space-y-6 min-w-0">

        <Section title="App details" subtitle="The basics people see first.">
          <div className="flex gap-5">
            <div className="flex-shrink-0">
              <button
                type="button"
                onClick={() => iconInputRef.current?.click()}
                className="w-24 h-24 rounded-2xl bg-dev-surface2 border-2 border-dashed border-dev-border
                  hover:border-yellow-400 flex flex-col items-center justify-center gap-1 overflow-hidden transition-colors"
              >
                {iconPreview
                  ? <img src={iconPreview} alt="App icon" className="w-full h-full object-cover" />
                  : <><ImagePlus className="w-6 h-6 text-dev-faint" /><span className="text-xs text-dev-muted">App icon</span></>}
              </button>
              <input ref={iconInputRef} type="file" accept="image/*" className="hidden"
                onChange={e => pickIcon(e.target.files?.[0])} />
              <p className="text-[11px] text-dev-faint mt-1.5 text-center">Square, 512×512</p>
            </div>
            <div className="flex-1 space-y-4 min-w-0">
              <Field label="App name" count={`${name.length}/30`}>
                <input value={name} onChange={e => setName(e.target.value)} maxLength={30}
                  placeholder="e.g. Riz Runner" className="field" />
              </Field>
              <Field label="Category">
                <select value={category} onChange={e => setCategory(e.target.value)} className="field">
                  {APP_CATEGORIES.map(cat => <option key={cat} value={cat}>{categoryLabel(cat)}</option>)}
                </select>
              </Field>
            </div>
          </div>

          <Field label="Short description" hint="Shown on the inbox card." count={`${shortDescription.length}/80`}>
            <input value={shortDescription} onChange={e => setShortDescription(e.target.value)} maxLength={80}
              placeholder="One line that makes people want to open it" className="field" />
          </Field>

          <Field label="Full description" count={`${description.length}/4000`}>
            <textarea value={description} onChange={e => setDescription(e.target.value)} maxLength={4000}
              rows={5} placeholder="What does your app do, and why will people love it?" className="field resize-y" />
          </Field>

          <Field label="Developer name" hint="How you'll appear to people.">
            <input value={developerName} onChange={e => setDeveloperName(e.target.value)}
              placeholder="Your name or studio" className="field" />
          </Field>
        </Section>

        <Section title="Where people get your app" subtitle="Where should the Open button take people?">
          <Field label="App link">
            <input value={url} onChange={e => setUrl(e.target.value)} type="url"
              placeholder="https://yourapp.com" className="field" />
          </Field>
          <Field label="Works on">
            <div className="flex flex-wrap gap-2">
              {APP_PLATFORMS.map(p => {
                const meta = PLATFORM_META[p] ?? { label: p, icon: Globe }
                const on = platforms.includes(p)
                return (
                  <button key={p} type="button" onClick={() => togglePlatform(p)}
                    className={`inline-flex items-center gap-2 text-sm px-4 py-2 rounded-full border transition-colors ${
                      on ? 'bg-yellow-400/10 border-yellow-400 text-yellow-400 font-medium'
                        : 'border-dev-border text-dev-muted hover:text-dev-text hover:bg-dev-surface2'
                    }`}>
                    <meta.icon className="w-4 h-4" /> {meta.label}
                  </button>
                )
              })}
            </div>
          </Field>
        </Section>

        <Section title="Graphics" subtitle="Optional, but apps with good images get opened more.">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
            <Field label="Feature banner" hint="1024×500, shown at the top of the card.">
              <button type="button" onClick={() => bannerInputRef.current?.click()}
                className="w-full aspect-[2/1] rounded-xl bg-dev-surface2 border-2 border-dashed border-dev-border
                  hover:border-yellow-400 flex items-center justify-center overflow-hidden transition-colors">
                {bannerPreview
                  ? <img src={bannerPreview} alt="Banner preview" className="w-full h-full object-cover" />
                  : <span className="text-sm text-dev-muted flex flex-col items-center gap-1"><ImagePlus className="w-5 h-5" /> Add banner</span>}
              </button>
              <input ref={bannerInputRef} type="file" accept="image/*" className="hidden"
                onChange={e => pickBanner(e.target.files?.[0])} />
            </Field>
            <Field label="Preview video" hint="A short clip of your app in action.">
              <button type="button" onClick={() => videoInputRef.current?.click()}
                className="w-full aspect-[2/1] rounded-xl bg-dev-surface2 border-2 border-dashed border-dev-border
                  hover:border-yellow-400 flex items-center justify-center overflow-hidden transition-colors">
                {videoFile
                  ? <span className="text-sm text-yellow-400 px-3 truncate">{videoFile.name}</span>
                  : <span className="text-sm text-dev-muted flex flex-col items-center gap-1"><Film className="w-5 h-5" /> Add video</span>}
              </button>
              <input ref={videoInputRef} type="file" accept="video/*" className="hidden"
                onChange={e => setVideoFile(e.target.files?.[0] ?? null)} />
            </Field>
          </div>

          <Field label="Screenshots" count={`${screenshotFiles.length}/${MAX_SCREENSHOTS}`}>
            <div className="flex flex-wrap gap-3">
              {screenshotPreviews.map((src, i) => (
                <div key={src} className="relative w-20 h-36 rounded-xl overflow-hidden border border-dev-border">
                  <img src={src} alt="" className="w-full h-full object-cover" />
                  <button type="button" onClick={() => removeScreenshot(i)} aria-label="Remove screenshot"
                    className="absolute top-1 right-1 bg-black/60 rounded-full p-1">
                    <X className="w-3 h-3 text-white" />
                  </button>
                </div>
              ))}
              {screenshotFiles.length < MAX_SCREENSHOTS && (
                <button type="button" onClick={() => screenshotsInputRef.current?.click()}
                  className="w-20 h-36 rounded-xl bg-dev-surface2 border-2 border-dashed border-dev-border
                    hover:border-yellow-400 flex flex-col items-center justify-center gap-1 text-dev-muted transition-colors">
                  <ImagePlus className="w-5 h-5" /><span className="text-xs">Add</span>
                </button>
              )}
              <input ref={screenshotsInputRef} type="file" accept="image/*" multiple className="hidden"
                onChange={e => pickScreenshots(e.target.files)} />
            </div>
          </Field>
        </Section>

        <section className="glass overflow-hidden">
          <button type="button" onClick={() => setShowMore(s => !s)}
            className="w-full flex items-center justify-between p-5 sm:px-6 text-left">
            <span>
              <span className="block text-base font-semibold text-dev-text">More details</span>
              <span className="block text-sm text-dev-muted mt-0.5">Language, audience and search keywords — optional</span>
            </span>
            <ChevronDown className={`w-5 h-5 text-dev-muted transition-transform ${showMore ? 'rotate-180' : ''}`} />
          </button>
          {showMore && (
            <div className="px-5 sm:px-6 pb-6 grid grid-cols-1 sm:grid-cols-2 gap-4">
              <Field label="Language">
                <select value={language} onChange={e => setLanguage(e.target.value)} className="field">
                  {LANGUAGES.map(([code, label]) => <option key={code} value={code}>{label}</option>)}
                </select>
              </Field>
              <Field label="Who it's for">
                <select value={ageRating} onChange={e => setAgeRating(e.target.value)} className="field">
                  {AGE_RATINGS.map(r => <option key={r} value={r}>{AGE_LABELS[r] ?? r}</option>)}
                </select>
              </Field>
              <Field label="Keywords" hint="Separate with commas.">
                <input value={tagsInput} onChange={e => setTagsInput(e.target.value)}
                  placeholder="game, puzzle, rewards" className="field" />
              </Field>
              <Field label="Version">
                <input value={version} onChange={e => setVersion(e.target.value)} placeholder="1.0.0" className="field" />
              </Field>
            </div>
          )}
        </section>

        {error && (
          <div className="rounded-2xl p-4 bg-red-500/10 border border-red-500/30 text-red-700 dark:text-red-400 text-sm">
            {error}
          </div>
        )}

        {/* Action bar */}
        <div className="sticky bottom-0 -mx-4 sm:mx-0 px-4 sm:px-5 py-4 bg-dev-surface/95 backdrop-blur border-t sm:border sm:rounded-2xl border-dev-border flex flex-col sm:flex-row sm:items-center gap-3 justify-between">
          <p className="text-sm text-dev-muted">
            {step
              ? step
              : valid
                ? 'Ready to publish.'
                : `Still needed: ${missing.join(', ')}.`}
          </p>
          <div className="flex gap-2">
            {onCancel && <Button variant="secondary" onClick={onCancel}>Cancel</Button>}
            <Button loading={submitting} disabled={!valid || submitting} onClick={handleRegister}>
              {submitting ? 'Publishing…' : 'Publish app'}
            </Button>
          </div>
        </div>
      </div>

      <div className="lg:sticky lg:top-24">
        <InboxPreview
          name={name}
          short={shortDescription}
          icon={iconPreview}
          banner={bannerPreview}
          category={category}
          developerName={developerName}
        />
        <p className="text-xs text-dev-muted mt-3 px-1">
          This is how your app appears when it lands in someone's inbox.
        </p>
      </div>
    </div>
  )
}
