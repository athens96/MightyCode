import { fenceLanguage } from '@/lib/code-fence';
import { highlight } from '@/lib/highlight';

describe('MC-259: a fence word that is an Object.prototype name', () => {
  for (const word of ['constructor', 'toString', '__proto__', 'valueOf']) {
    it(`\`\`\`${word} draws as a code block`, () => {
      const { label, language } = fenceLanguage(word);
      // CodeFence (assistant-markdown.tsx) calls exactly this for the block.
      expect(() => highlight('let a = 1', language)).not.toThrow();
      expect(label).toBe(word);
      expect(language).toBe('plain');
    });
  }
});
