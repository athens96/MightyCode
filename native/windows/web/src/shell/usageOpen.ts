// MC-492: 사용 내역 보기 from anywhere in the window (the bot home's budget card and head): the shell opens the usage report it
// keeps (UsageReportPanel), as the menu's Show usage does.
export const openUsageReportEvent = 'mighty:open-usage-report';

export function openUsageReport() {
  window.dispatchEvent(new CustomEvent(openUsageReportEvent));
}
