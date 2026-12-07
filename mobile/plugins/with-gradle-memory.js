// The Expo template gives the Gradle daemon 2 GB of heap and 512 MB of class metadata (gradle.properties
// org.gradle.jvmargs). With expo-updates the release build's D8 dex merge (mergeExtDexRelease) ran out of
// Metaspace, so the generated android/ project asks for more. Build machines only; nothing ships in the app.
const { withGradleProperties } = require('expo/config-plugins');

const KEY = 'org.gradle.jvmargs';
const VALUE = '-Xmx4096m -XX:MaxMetaspaceSize=1024m -XX:+HeapDumpOnOutOfMemoryError -Dfile.encoding=UTF-8';

module.exports = function withGradleMemory(config) {
  return withGradleProperties(config, (next) => {
    const items = next.modResults.filter((item) => !(item.type === 'property' && item.key === KEY));
    items.push({ type: 'property', key: KEY, value: VALUE });
    next.modResults = items;
    return next;
  });
};
