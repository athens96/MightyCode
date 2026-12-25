import { useEffect } from 'react';
import { startStoredData } from '@/store/stored-data';

/** Keeps the last data of each computer on the phone while the app's screens are up (MC-545). Draws nothing. */
export function StoredDataRoot() {
  useEffect(() => startStoredData(), []);
  return null;
}
