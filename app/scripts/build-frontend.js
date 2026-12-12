// 画面をバンドルして dist/ に出力する
const esbuild = require('esbuild');
const fs = require('fs');
const path = require('path');

const root = path.resolve(__dirname, '..');
const dist = path.join(root, 'dist');
fs.mkdirSync(dist, { recursive: true });
for (const f of ['index.html', 'style.css']) {
	fs.copyFileSync(path.join(root, 'frontend', f), path.join(dist, f));
}
// シンボルなどの画像
fs.cpSync(path.join(root, 'frontend', 'assets'), path.join(dist, 'assets'), { recursive: true });

esbuild.build({
	entryPoints: [path.join(root, 'frontend', 'main.ts')],
	bundle: true,
	outfile: path.join(dist, 'app.js'),
	format: 'iife',
	target: 'es2020',
	logLevel: 'info'
}).catch(() => process.exit(1));
