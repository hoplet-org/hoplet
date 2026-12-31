import { createFileRoute } from '@tanstack/react-router'
import { MachinesPage } from '@/components/app/machines-page'

export const Route = createFileRoute('/_app/settings/machines')({
  staticData: { crumb: 'Machines' },
  component: MachinesPage,
})
