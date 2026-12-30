import { createRoot } from 'react-dom/client'
import '@fontsource-variable/geist/wght.css'
import '../theme.css'
import { Review } from './Review'

createRoot(document.getElementById('root')!).render(<Review initialLocale={location.pathname.startsWith('/zh/') ? 'zh' : 'en'} />)
