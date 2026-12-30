export const LOG = [
  "log",
  "-z",
  "--no-show-signature",
  "--encoding=UTF-8",
  "--format=%H%x00%P%x00%ct%x00%an%x00%s",
  "-n300",
  "--date-order",
  "--ignore-missing",
  "--branches",
  "--remotes",
  "HEAD",
  "--",
];

export const CHECK = ["show-ref", "--head"];

const FIELDS = 5;
const MINUTE = 60;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const MONTHS = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ");

export function commits(text) {
  const fields = text.split("\0");
  const found = [];
  for (let at = 0; at + FIELDS <= fields.length; at += FIELDS) {
    const [hash, parents, time, author, subject] = fields.slice(
      at,
      at + FIELDS,
    );
    found.push({
      hash,
      parents: parents ? parents.split(" ") : [],
      time: Number(time),
      author,
      subject,
    });
  }
  return found;
}

export function age(time, now) {
  const seconds = now - time;
  if (seconds < MINUTE) return "now";
  if (seconds < HOUR) return `${Math.floor(seconds / MINUTE)}m`;
  if (seconds < DAY) return `${Math.floor(seconds / HOUR)}h`;
  if (seconds < 30 * DAY) return `${Math.floor(seconds / DAY)}d`;
  const then = new Date(time * 1000);
  const month = MONTHS[then.getMonth()];
  const year = then.getFullYear();
  if (year === new Date(now * 1000).getFullYear())
    return `${month} ${then.getDate()}`;
  return `${month} ${year}`;
}

export function agesChanged(listed, drawn, now) {
  return listed.some(({ time }) => age(time, drawn) !== age(time, now));
}
