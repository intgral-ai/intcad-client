import { fileURLToPath } from 'node:url';
import ts from 'typescript';

// Vite transpiles without checking names. Check page-local bindings without
// installing the external playground or requiring its declarations in CI.
const root = fileURLToPath(new URL('../../src/', import.meta.url));
const files = ts.sys.readDirectory(root, ['.ts', '.tsx']);
if (!files.length) throw new Error(`No page sources in ${root}`);
const program = ts.createProgram(files, {
  noEmit: true, noResolve: true, skipLibCheck: true, types: [],
  target: ts.ScriptTarget.ESNext, jsx: ts.JsxEmit.Preserve,
});
// Unknown name, unknown name with suggestion, shorthand without a binding.
const errors = [
  ...program.getSyntacticDiagnostics(),
  ...program.getSemanticDiagnostics().filter(d => [2304, 2552, 18004].includes(d.code)),
];
if (errors.length) {
  console.error(ts.formatDiagnostics(errors, {
    getCurrentDirectory: ts.sys.getCurrentDirectory,
    getCanonicalFileName: name => name,
    getNewLine: () => '\n',
  }));
  process.exitCode = 1;
}
