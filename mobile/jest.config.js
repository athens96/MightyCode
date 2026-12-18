const { transformIgnorePatterns } = require('jest-expo/jest-preset');

// @noble/hashes 2 ships ES modules only, so Babel transforms it like the React Native packages jest-expo already lets through.
const ESM_PACKAGES = '@noble/hashes';
const NODE_MODULES = '/node_modules/(?!(';

/** @type {import('jest').Config} */
module.exports = {
  preset: 'jest-expo',
  testEnvironment: 'node',
  testMatch: ['**/src/__tests__/**/*.test.ts'],
  setupFiles: ['<rootDir>/jest.setup.js'],
  moduleNameMapper: {
    '^@/(.*)$': '<rootDir>/src/$1',
  },
  transformIgnorePatterns: transformIgnorePatterns.map((pattern) =>
    pattern.startsWith(NODE_MODULES) ? pattern.replace(NODE_MODULES, `${NODE_MODULES}${ESM_PACKAGES}|`) : pattern,
  ),
};
