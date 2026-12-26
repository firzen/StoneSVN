const {test}=require('node:test')
const assert=require('node:assert/strict')
const ts=require('typescript'), fs=require('node:fs'),vm=require('node:vm')
const context={exports:{}}
vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/utils/textCompare.ts','utf8'),{compilerOptions:{module:ts.ModuleKind.CommonJS}}).outputText,context)
const {compareRows,changedRange,syntaxReader}=context.exports
const plain=x=>JSON.parse(JSON.stringify(x))
test('full-file alignment preserves context, replacement, insertion and deletion line numbers',()=>{
const rows=compareRows('a\nb\nc\nd\n','a\nB\nnew\nc\n','@@ -1,4 +1,4 @@\n a\n-b\n+B\n+new\n c\n-d\n')
assert.deepEqual(plain(rows).map(r=>[r.old||null,r.new||null,r.left??null,r.right??null,r.kind]),[[1,1,'a','a','context'],[2,2,'b','B','changed'],[null,3,null,'new','changed'],[3,4,'c','c','context'],[4,null,'d',null,'removed']])
})
test('empty files, CRLF and omitted hunk counts are handled',()=>{
assert.equal(compareRows('','', '').length,0)
assert.equal(compareRows('','new\n','@@ -0,0 +1 @@\n+new')[0].new,1)
assert.equal(compareRows('old\r\n','','@@ -1 +0,0 @@\n-old')[0].left,'old')
assert.deepEqual(plain(changedRange('const old = 1','const new = 1')),[6,9])
})
test('syntax recognizes historical PHP URLs and multiline comments without HTML injection',()=>{
const read=syntaxReader('/* begin\nend */ return "<script>";','https://user@host/file.php@3213')
const tokens=[read('/* begin',1),read('end */ return "<script>";',2)]
assert.equal(tokens[0][0].kind,'comment')
assert.equal(tokens[1][0].kind,'comment')
assert.ok(tokens[1].some(t=>t.kind==='keyword'&&t.text==='return'))
assert.ok(tokens[1].some(t=>t.kind==='string'&&t.text==='"<script>"'))
assert.equal(tokens[1].map(t=>t.text).join(''),'end */ return "<script>";')
})
test('separate hunks preserve unchanged contents between and after changes',()=>{
const rows=compareRows('a\nb\nc\nd\ne','A\nb\nc\nD\ne','@@ -1 +1 @@\n-a\n+A\n@@ -4 +4 @@\n-d\n+D')
assert.equal(rows.length,5);assert.equal(rows[2].left,'c');assert.equal(rows[4].right,'e');assert.equal(rows[3].block,1)
})

test('unified rows retain SVN file/hunk headers and literal plus/minus source lines',()=>{
const rows=context.exports.unifiedRows('Index: a.php\n===\n--- a.php (revision 1)\n+++ a.php (working copy)\n@@ -1 +1 @@\n---old\n+++new\n')
assert.equal(rows[2].left,'--- a.php (revision 1)')
assert.equal(rows[3].left,'+++ a.php (working copy)')
assert.equal(rows[4].kind,'meta')
assert.equal(rows[5].left,'--old');assert.equal(rows[5].kind,'removed')
assert.equal(rows[6].right,'++new');assert.equal(rows[6].kind,'added')
})

test('search finds rows lazily, wraps both ways and counts a matching pair once', () => {
  const { matchIndex } = context.exports
  let reads = 0
  const rows = [{ left: 'hit', right: 'hit' }, { left: 'HIT' }, { get right() { reads++; return 'hit' } }]
  const find = matchIndex(rows, 'hit')
  assert.equal(find(-1, 1).row, 0)
  assert.equal(reads, 0)
  assert.equal(find(0, 1).row, 2)
  assert.equal(find(1, 1).row, 0)
  assert.equal(find(0, -1).row, 2)
  assert.equal(find(1, -1).row, 0)
  assert.equal(matchIndex(rows, 'missing')(-1, 1), undefined)
  assert.equal(matchIndex(rows, 'hit')(-1, -1).row, 2)
})

test('search and change highlights preserve syntax across overlapping boundaries', () => {
  const { highlightParts } = context.exports
  const value = 'const 11 11'
  const tokens = syntaxReader(value, 'a.js')(value, 1)
  const parts = highlightParts(value, tokens, [4, 7], 't 1')
  assert.equal(parts.map(p => p.text).join(''), value)
  assert.equal(parts.filter(p => p.match).map(p => p.text).join(''), 't 1')
  assert.equal(parts.filter(p => p.changed).map(p => p.text).join(''), 't 1')
  assert.deepEqual(plain(parts.filter(p => p.match).map(p => p.kind)), ['keyword', '', 'number'])
  const adjacent = highlightParts('aaaaa', [{ text: 'aaaaa', start: 0, kind: '' }], [1, 3], 'aa')
  assert.deepEqual(plain(adjacent.map(p => [p.changed, p.match])), [[false,true],[true,true],[true,true],[false,true],[false,false]])
})

test('unified replacements pair within each block without full file contents', () => {
  const rows = context.exports.unifiedRows('@@ -90,3 +90,4 @@\n-abc\n+axxc\n+extra\n same\n-old\n\\ No newline at end of file\n+older')
  assert.deepEqual(plain(rows.map(r => r.change)), [null, [1,2], [1,3], null, null, [3,3], null, [3,5]])
  assert.equal(rows[7].block, 1)
})

test('patch syntax tracks each side independently and resets across omitted lines', () => {
  const rows = context.exports.unifiedRows('@@ -8,2 +8,2 @@\n-/* old\n+new\n return\n@@ -30 +30 @@\n return')
  const old = syntaxReader(rows, 'file.php', 'left')
  const next = syntaxReader(rows, 'file.php', 'right')
  assert.equal(old('return', 9)[0].kind, 'comment')
  assert.equal(next('return', 9)[0].kind, 'keyword')
  assert.equal(old('return', 30)[0].kind, 'keyword')
})

test('worker index reconstructs identical split and unified windows with CRLF, comments and empty lines', () => {
  const worker = { exports: {}, require: () => context.exports }
  vm.runInNewContext(ts.transpileModule(fs.readFileSync('src/utils/rowIndex.ts', 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText, worker)
  const { buildRowIndex, indexedRows } = worker.exports
  const original = '/*\r\nold\r\n*/\r\n\r\nend'
  const modified = '/*\r\nnew\r\nextra\r\n*/\r\n\r\nend'
  const diff = 'Index: file.ts\r\n@@ -1,5 +1,6 @@\r\n /*\r\n-old\r\n+new\r\n+extra\r\n */\r\n \r\n end'
  for (const split of [true, false]) {
    const { rows, index } = buildRowIndex({ original, modified, diff, file: 'file.ts', split })
    const view = indexedRows(index, original, modified, diff)
    assert.deepEqual(plain(view.slice(0, view.length)), plain(rows))
    assert.equal(view.slice(1, 2)[0], view.slice(1, 2)[0])
    assert.equal(syntaxReader('', 'file.ts', 'left', index.left)('old', 2)[0].kind, 'comment')
  }
})
