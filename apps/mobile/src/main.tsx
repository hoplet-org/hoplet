import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { FluidProvider } from '@hoplet/ui/lib/fluid-provider'
import { Toaster } from '@hoplet/ui/toast'
import App from './App'
import './index.css'

const dark = window.matchMedia('(prefers-color-scheme: dark)')
const applyTheme = () => document.documentElement.classList.toggle('dark', dark.matches)
dark.addEventListener('change', applyTheme)
applyTheme()

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <FluidProvider>
      <App />
      <Toaster position="top-center" />
    </FluidProvider>
  </StrictMode>,
)
