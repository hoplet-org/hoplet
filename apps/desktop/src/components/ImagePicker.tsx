import { ImageUp, Link2, Loader2, RotateCcw, Sparkles } from 'lucide-react'
import { useEffect, useState } from 'react'
import { AvatarPicker } from '@hoplet/ui/avatar-picker'
import { Banner, BannerDescription } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { Field, FieldDescription, FieldLabel } from '@hoplet/ui/field'
import { FileUpload } from '@hoplet/ui/file-upload'
import { Input } from '@hoplet/ui/input'
import { sentenceCaseError } from '@/lib/format'
import { avatarPreset } from '@hoplet/ui/user-avatar'
import { useExternalImagePreview, useServerMediaUrl } from './MediaImage'
import { SegmentedControl } from './SegmentedControl'

const MAX_RAW_UPLOAD_BYTES = 5 * 1024 * 1024
const MAX_UPLOAD_BYTES = 750 * 1024
const ACCEPTED_TYPES = new Set(['image/png', 'image/jpeg', 'image/webp', 'image/gif'])

interface ImagePickerProps {
  currentUrl?: string | null
  presets?: boolean
  /** Used for the initials option and preview. */
  name?: string
  /** Lets the preview resolve server-hosted images. */
  serverId?: string | null
  /** Crop uploaded raster images to a square (avatars). */
  square?: boolean
  busy?: boolean
  onUpload: (contentType: string, dataBase64: string) => Promise<void>
  onSelectUrl: (url: string) => Promise<void>
  onReset: () => Promise<void>
}

function readAsDataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result ?? ''))
    reader.onerror = () => reject(new Error('Could not read the selected file.'))
    reader.readAsDataURL(blob)
  })
}

async function prepareUpload(
  file: File,
  { square = false }: { square?: boolean },
): Promise<{ contentType: string; dataBase64: string }> {
  if (file.size > MAX_RAW_UPLOAD_BYTES) {
    throw new Error('Choose an image smaller than 5 MB.')
  }
  const type = file.type.toLowerCase()
  if (!ACCEPTED_TYPES.has(type)) {
    throw new Error('Use a PNG, JPEG, WebP, or GIF image.')
  }
  // Keep small GIFs intact (preserves animation), and non-square small uploads as-is.
  if (type === 'image/gif') {
    if (file.size > MAX_UPLOAD_BYTES) {
      throw new Error('GIF files must be 750 KB or smaller.')
    }
    const dataUrl = await readAsDataUrl(file)
    const idx = dataUrl.indexOf(',')
    return { contentType: type, dataBase64: idx >= 0 ? dataUrl.slice(idx + 1) : dataUrl }
  }

  // Decode and crop (square avatars -> 256px) or resize (logos -> 512px max).
  const img = await new Promise<HTMLImageElement>((resolve, reject) => {
    const el = new Image()
    const objUrl = URL.createObjectURL(file)
    el.onload = () => {
      URL.revokeObjectURL(objUrl)
      resolve(el)
    }
    el.onerror = () => {
      URL.revokeObjectURL(objUrl)
      reject(new Error('Could not decode that image file.'))
    }
    el.src = objUrl
  })

  const maxSide = square ? 256 : 512
  let sx = 0
  let sy = 0
  let sw = img.width
  let sh = img.height
  let dw = img.width
  let dh = img.height

  if (square) {
    const side = Math.min(img.width, img.height)
    sx = Math.floor((img.width - side) / 2)
    sy = Math.floor((img.height - side) / 2)
    sw = side
    sh = side
    dw = Math.min(side, maxSide)
    dh = dw
  } else if (img.width > maxSide || img.height > maxSide) {
    const scale = maxSide / Math.max(img.width, img.height)
    dw = Math.max(1, Math.round(img.width * scale))
    dh = Math.max(1, Math.round(img.height * scale))
  } else if (file.size <= MAX_UPLOAD_BYTES) {
    const dataUrl = await readAsDataUrl(file)
    const idx = dataUrl.indexOf(',')
    return { contentType: type, dataBase64: idx >= 0 ? dataUrl.slice(idx + 1) : dataUrl }
  }

  const canvas = document.createElement('canvas')
  canvas.width = dw
  canvas.height = dh
  const ctx = canvas.getContext('2d')
  if (!ctx) throw new Error('Canvas unavailable.')
  ctx.drawImage(img, sx, sy, sw, sh, 0, 0, dw, dh)

  const outType = type === 'image/jpeg' ? 'image/jpeg' : 'image/png'
  const outUrl = canvas.toDataURL(outType, 0.88)
  const idx = outUrl.indexOf(',')
  const b64 = idx >= 0 ? outUrl.slice(idx + 1) : outUrl
  if (b64.length * 0.75 > MAX_UPLOAD_BYTES) {
    const jpegUrl = canvas.toDataURL('image/jpeg', 0.8)
    const jIdx = jpegUrl.indexOf(',')
    return { contentType: 'image/jpeg', dataBase64: jIdx >= 0 ? jpegUrl.slice(jIdx + 1) : jpegUrl }
  }
  return { contentType: outType, dataBase64: b64 }
}

export function ImagePicker({
  currentUrl,
  presets = false,
  name = '',
  serverId,
  square = false,
  busy = false,
  onUpload,
  onSelectUrl,
  onReset,
}: ImagePickerProps) {
  type PickerMode = 'presets' | 'upload' | 'link'
  const modeOptions: { value: PickerMode; label: string; icon: typeof ImageUp }[] = presets
    ? [
        { value: 'presets', label: 'Presets', icon: Sparkles },
        { value: 'upload', label: 'Upload', icon: ImageUp },
        { value: 'link', label: 'Image URL', icon: Link2 },
      ]
    : [
        { value: 'upload', label: 'Upload', icon: ImageUp },
        { value: 'link', label: 'Image URL', icon: Link2 },
      ]

  const initialExternal = currentUrl && currentUrl.startsWith('https://') ? currentUrl : ''
  const [mode, setMode] = useState<PickerMode>(presets ? 'presets' : 'upload')
  const [urlInput, setUrlInput] = useState(initialExternal)
  const [uploadKey, setUploadKey] = useState(0)
  const [working, setWorking] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    setUrlInput(initialExternal)
  }, [initialExternal])

  const preview = useExternalImagePreview(mode === 'link' ? urlInput : '')
  const disabled = busy || working
  const resolved = useServerMediaUrl(serverId, presets ? currentUrl : null)

  async function handleFile(file: File) {
    setError(null)
    setWorking(true)
    try {
      const { contentType, dataBase64 } = await prepareUpload(file, { square })
      await onUpload(contentType, dataBase64)
    } catch (e) {
      const message = sentenceCaseError(e)
      setError(message)
      throw new Error(message)
    } finally {
      setWorking(false)
    }
  }

  async function handleLinkSubmit() {
    const trimmed = urlInput.trim()
    if (!trimmed.startsWith('https://')) {
      setError('Image URL must start with https://')
      return
    }
    setError(null)
    setWorking(true)
    try {
      await onSelectUrl(trimmed)
    } catch (err) {
      setError(sentenceCaseError(err))
    } finally {
      setWorking(false)
    }
  }

  async function handlePreset(id: string) {
    setError(null)
    setWorking(true)
    try {
      await onSelectUrl(id)
    } catch (err) {
      setError(sentenceCaseError(err))
    } finally {
      setWorking(false)
    }
  }

  async function handleReset() {
    setError(null)
    setWorking(true)
    try {
      await onReset()
      setUrlInput('')
      setUploadKey((k) => k + 1)
    } catch (err) {
      setError(sentenceCaseError(err))
    } finally {
      setWorking(false)
    }
  }

  return (
    <div className="space-y-3.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <SegmentedControl<PickerMode>
          aria-label="Image source"
          value={mode}
          onChange={(next) => {
            setMode(next)
            setError(null)
          }}
          options={modeOptions}
        />

        {currentUrl && (
          <Button
            type="button"
            variant="ghost"
            size="compact"
            leadingIcon={RotateCcw}
            disabled={disabled}
            onClick={() => void handleReset()}
          >
            Reset to default
          </Button>
        )}
      </div>

      {error && mode !== 'upload' && (
        <Banner role="alert" status="error" contrast="high" size="compact">
          <BannerDescription>{error}</BannerDescription>
        </Banner>
      )}

      {mode === 'presets' && (
        <AvatarPicker
          value={currentUrl}
          previewUrl={resolved}
          // A custom image that cannot be resolved here would preview as initials.
          hidePreview={!!currentUrl && !avatarPreset(currentUrl) && !resolved}
          name={name}
          disabled={disabled}
          selectOnArrow={false}
          onChange={(id) => {
            if (id) void handlePreset(id)
            else if (currentUrl) void handleReset()
          }}
        />
      )}

      {mode === 'upload' && (
        <FileUpload
          key={uploadKey}
          label="Drop an image here, or choose a file"
          hint={
            square
              ? 'PNG, JPEG, WebP, or GIF · up to 5 MB, automatically cropped and resized'
              : 'PNG, JPEG, WebP, or GIF · up to 5 MB, automatically resized to 512px'
          }
          accept="image/png,image/jpeg,image/webp,image/gif"
          busy={disabled}
          error={error}
          onFile={handleFile}
          onClear={() => setError(null)}
        />
      )}

      {mode === 'link' && (
        <div className="space-y-2.5">
          <Field>
            <FieldLabel htmlFor="desktop-image-url">Image URL</FieldLabel>
            <div className="flex flex-wrap items-center gap-2">
              <Input
                id="desktop-image-url"
                type="url"
                spellCheck={false}
                value={urlInput}
                onChange={(e) => {
                  setUrlInput(e.target.value)
                  setError(null)
                }}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault()
                    void handleLinkSubmit()
                  }
                }}
                placeholder="https://example.com/avatar.png"
                className="min-w-[220px] flex-1 font-mono"
              />
              <Button
                type="button"
                variant="primary"
                size="compact"
                loading={disabled}
                disabled={!urlInput.trim()}
                onClick={() => void handleLinkSubmit()}
              >
                Use URL
              </Button>
            </div>
            <FieldDescription>
              Direct HTTPS link to a publicly reachable PNG, JPEG, WebP, or GIF (max 768 KB).
            </FieldDescription>
          </Field>

          {preview.valid && (
            <div className="flex items-center gap-3 rounded-lg border border-border/80 bg-surface/50 px-3 py-2">
              <div className="grid size-10 shrink-0 place-items-center overflow-hidden rounded-lg border border-border/70 bg-card">
                {preview.loading ? (
                  <Loader2 className="size-4 animate-spin text-muted-foreground" />
                ) : preview.src ? (
                  <img
                    src={preview.src}
                    alt="URL preview"
                    className="size-full object-cover"
                  />
                ) : (
                  <span className="text-micro text-muted-foreground">Error</span>
                )}
              </div>
              <div className="min-w-0 flex-1 text-caption">
                {preview.loading ? (
                  <p className="text-muted-foreground">Loading preview…</p>
                ) : preview.error ? (
                  <p className="text-fail">{sentenceCaseError(preview.error)}</p>
                ) : (
                  <p className="truncate text-muted-foreground">Live preview ready</p>
                )}
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  )
}
