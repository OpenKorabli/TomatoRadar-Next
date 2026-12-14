import { readFileSync } from 'node:fs';
import ts from 'typescript';

/**
 * Loads one of the pure TypeScript selector modules in Node's test runner.
 *
 * Node cannot resolve relative imports from data URLs, so runtime
 * dependencies are compiled first and their URLs are substituted into the
 * importer's source. Type-only imports are erased by the transpiler.
 */
export function compileModule(relativePath, dependencies = {}) {
  const source = readFileSync(new URL(relativePath, import.meta.url), 'utf8');
  let rewritten = source;
  for (const [specifier, url] of Object.entries(dependencies)) {
    rewritten = rewritten
      .split(`'${specifier}'`)
      .join(`'${url}'`)
      .split(`"${specifier}"`)
      .join(`"${url}"`);
  }
  const compiled = ts.transpileModule(rewritten, {
    compilerOptions: {
      module: ts.ModuleKind.ESNext,
      target: ts.ScriptTarget.ES2022,
      verbatimModuleSyntax: false,
    },
  }).outputText;
  return `data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`;
}

export async function loadModule(relativePath, dependencies = {}) {
  return import(compileModule(relativePath, dependencies));
}
