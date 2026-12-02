import { REDACTED_SECRET, redactNotificationText } from '@/lib/push/redact';

describe('redactNotificationText', () => {
  it.each([
    ['Clone https://alice:S3cretPassw0rd@git.example.com/repo.git', 'S3cretPassw0rd'],
    ['Login with password: hunter2-very-secret', 'hunter2-very-secret'],
    ['Use JWT eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U', 'eyJhbGciOiJIUzI1NiJ9'],
    ['export DATABASE_URL=postgres://admin:pa55word@db.internal/app', 'pa55word'],
    ['Configure AKIAIOSFODNN7EXAMPLE and wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY', 'wJalrXUtnFEMI'],
    ['curl -H "Authorization: Bearer sk-live-abcdef0123456789abcdef" https://api.example.com', 'sk-live-'],
    ['API_TOKEN=abc123def456 npm run deploy', 'abc123def456'],
    ['push with ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 'ghp_'],
  ])('takes the secret out of %s', (text, secret) => {
    const out = redactNotificationText(text);
    expect(out).not.toContain(secret);
    expect(out).toContain(REDACTED_SECRET);
  });

  it.each([
    'Run the unit tests in src/components/loops.tsx',
    'Commit 3f2a9c1d4e5b6a7c8d9e0f1a2b3c4d5e6f7a8b9c',
    '테스트 고치기와 빌드 확인',
    'Update README.md: describe the token budget',
  ])('leaves ordinary text alone: %s', (text) => {
    expect(redactNotificationText(text)).toBe(text);
  });
});
