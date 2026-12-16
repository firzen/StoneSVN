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
