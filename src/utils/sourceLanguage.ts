/** Detect source syntax after removing an SVN peg revision from a file target. */
export function sourceLanguage(file: string): string {
  const path = file.replace(/@(?:\d+|HEAD|BASE|COMMITTED|PREV|\{[^}]+\})?$/i, '')
  const name = path.split(/[\\/]/).pop() || ''
  const extension = name.includes('.') ? name.split('.').pop()!.toLowerCase() : ''
  return ({ ts: 'typescript', tsx: 'typescript', js: 'javascript', jsx: 'javascript', vue: 'html', php: 'php', py: 'python', rs: 'rust', html: 'html', css: 'css', scss: 'css', json: 'javascript' } as Record<string, string>)[extension] || 'plaintext'
}
