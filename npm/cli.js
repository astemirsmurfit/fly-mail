#!/usr/bin/env node
import {spawnSync} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {readFileSync, writeFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {resolve} from 'node:path';
import {FlyMail} from './client.js';

const root = new URL('../', import.meta.url);
const version = JSON.parse(readFileSync(new URL('package.json', root), 'utf8')).version;
const command = process.argv[2] || 'help';
try {
  switch (command) {
    case 'init': {
      const template = readFileSync(new URL('postbox.conf.example', root), 'utf8');
      writeFileSync('postbox.conf', template.replace(/^PASSWORD=$/m, 'PASSWORD=' + randomBytes(32).toString('hex')),
        {flag: 'wx', mode: 0o600});
      console.log('Created postbox.conf. Set ADDRESS and provide fullchain.pem and key.pem before starting.');
      break;
    }
    case 'build':
    case 'check':
    case 'start':
    case 'doctor':
    case 'hash-password':
    case 'backup':
    case 'restore': {
      const manifest = fileURLToPath(new URL('Cargo.toml', root));
      const target = resolve('.fly-mail', 'target');
      const args = command === 'check' ? ['check'] : [command, ...process.argv.slice(3)];
      const result = spawnSync('cargo', [command === 'build' ? 'build' : 'run', '--locked', '--release',
        '--manifest-path', manifest, '--target-dir', target, ...(command === 'build' ? [] : ['--', ...args])], {stdio: 'inherit'});
      if (result.error) throw result.error;
      process.exitCode = result.status ?? 1;
      break;
    }
    case 'token': console.log(randomBytes(32).toString('hex')); break;
    case 'status': console.log(JSON.stringify(await new FlyMail().status(), null, 2)); break;
    case '--version': console.log(version); break;
    case 'help':
    case '--help':
      console.log('FlyMail ' + version + '\nUsage: fly-mail init | build | check | start | doctor | hash-password | backup [FILE] | restore FILE | token | status | --version\nBuild, check, doctor, hash-password, backup, restore and start require Cargo and a native C toolchain.');
      break;
    default: throw new Error('Unknown command. Run fly-mail --help.');
  }
} catch (error) {
  console.error(error.code === 'EEXIST' ? 'postbox.conf already exists. No changes made.' : error.message);
  process.exitCode = 1;
}
