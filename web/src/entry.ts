// The sample must boot without mounting the portal's session or config effects.
if ((import.meta.env.DEV || import.meta.env.VITE_REVIEW_DEMO === 'true') && /^\/(zh|en)\/demo\/?$/.test(location.pathname)) {
  void import('./demo/main')
} else {
  void import('./main')
}
