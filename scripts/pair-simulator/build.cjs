// Bundle only two React Native screens. No app entry point, backend, account, camera or credentials.
const path = require('node:path');
const fs = require('node:fs');
const esbuild = require('../../relay/cloudflare/node_modules/esbuild');
const mobile = path.resolve(__dirname, '../../mobile');
const output = process.argv[2];
const stubs = {
  'expo-camera': 'export const CameraView = () => null, useCameraPermissions = () => [{granted:false}, unavailable];',
  'expo-router': 'export const router={push: route => window.openFixture(route)}, useLocalSearchParams=()=>({});',
  'expo-haptics': 'export const selectionAsync = async () => {};',
  'react-native-safe-area-context': 'export const useSafeAreaInsets=()=>({top:0,left:0,bottom:0,right:0});',
  '@/api/client': 'export const describeError = String, probeHost = unavailable;',
  '@/components/icons': 'export const Icon = () => null;',
  '@/components/pending': 'export const PendingBars = () => null, usePendingShown = () => false;',
  '@/lib/pairing': 'export const pairingUrlFromSearchParams=()=>null, parsePairingUrl=unavailable, relayTransportError=unavailable;',
  '@/store/hosts': 'export const useHostsStore = () => unavailable;',
  '@/store/toast': 'export const showToast = unavailable;',
};
fs.writeFileSync(path.join(output, 'index.html'), `<!doctype html><html lang="ko"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'self'; style-src 'unsafe-inline'">
<style>body{margin:0}#root{height:100vh;display:flex;flex-direction:column}</style>
<div id="root"></div><script src="screens.js"></script></html>`);
esbuild.build({
  absWorkingDir: mobile,
  stdin: { loader: 'tsx', resolveDir: mobile, contents: `
    import {createRoot} from 'react-dom/client';
    import {View, Text} from 'react-native';
    import {resetLanguage, t} from '@/lib/i18n';
    import {usePalette} from '@/theme';
    import Connect from './app/connect';
    import Pair from './app/pair';
    resetLanguage('ko');
    const root=createRoot(document.getElementById('root'));
    function Page({pair}) {
      const palette=usePalette();
      return <View style={{flex:1,backgroundColor:palette.background}}>
        <Text style={{fontWeight:'600',fontSize:17,textAlign:'center',paddingVertical:13,color:palette.text}}>
          {t(pair?'phone.pair.title':'phone.connect.title')}
        </Text>
        {pair?<Pair/>:<Connect/>}
      </View>
    }
    window.openFixture = route => {
      if (route!=='/pair') throw Error('Unknown route');
      root.render(<Page pair/>);
    };
    root.render(<Page/>);
    // Only exercise local navigation. Never touch the camera permission or connect actions.
    let phase = 'connect';
    function verify() {
      const button = key => [...document.querySelectorAll('[role=button],button')]
        .find(el => el.innerText.trim() === t(key) && el.getBoundingClientRect().height > 0);
      const shows = key => document.body.innerText.includes(t(key));
      const qr = shows('phone.pair.title') && shows('phone.pair.permissionNeeded');
      const scan = button('phone.connect.scan');
      const manual = button('phone.pair.mode.manual');
      const back = button('phone.pair.mode.qr');
      if (phase === 'connect' && shows('phone.connect.title') && scan) {
        phase = 'qr';
        scan.click();
      } else if (phase === 'qr' && qr && manual) {
        phase = 'manual';
        manual.click();
      } else if (phase === 'manual' && shows('phone.pair.linkLabel') && document.querySelector('textarea') && back) {
        phase = 'return';
        back.click();
      } else if (phase === 'return' && qr && !document.querySelector('textarea')) {
        requestAnimationFrame(() => window.webkit.messageHandlers.ready.postMessage('pair'));
        return;
      }
      requestAnimationFrame(verify);
    }
    requestAnimationFrame(verify);
  ` },
  bundle: true, minify: true, jsx: 'automatic', outfile: path.join(output, 'screens.js'),
  define: { 'process.env.NODE_ENV': '"production"', __DEV__: 'false' },
  alias: { 'react-native': 'react-native-web' },
  plugins: [{name:'fixture', setup(build) {
    build.onResolve({filter:/.*/}, ({path}) =>
      Object.hasOwn(stubs, path) ? {path, namespace:'stub'} : undefined);
    build.onLoad({filter:/.*/, namespace:'stub'}, ({path}) => ({
      contents: 'function unavailable(){throw Error("Offline fixture")} '+stubs[path],
    }));
  }}],
}).catch(() => { process.exitCode = 1; });
