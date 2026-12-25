import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { Toaster } from '@hoplet/ui/toast'
import App from './App'
import { ErrorBoundary } from './components/ErrorBoundary'
import { TooltipProvider } from '@hoplet/ui/tooltip'
import { FluidProvider } from '@hoplet/ui/lib/fluid-provider'
import { FluidPreferencesSync, PreferencesProvider } from './lib/preferences'
import { errorPlace } from './lib/errorPlace'
import { countTelemetry } from './lib/ipc'
import './index.css'

window.addEventListener('error', (e) => countTelemetry('error.ui', errorPlace(e.error)))
window.addEventListener('unhandledrejection', (e) => {
  // A failed command rejects with text and is already counted by name.
  if (e.reason instanceof Error) countTelemetry('error.ui', errorPlace(e.reason))
})

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 10_000,
      retry: 1,
      refetchOnWindowFocus: false,
    },
  },
})

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <FluidProvider>
        <TooltipProvider>
          <PreferencesProvider>
            <FluidPreferencesSync />
            <ErrorBoundary title="Hoplet Desktop hit an unexpected error">
              <App />
            </ErrorBoundary>
            <Toaster />
          </PreferencesProvider>
        </TooltipProvider>
      </FluidProvider>
    </QueryClientProvider>
  </StrictMode>,
)
