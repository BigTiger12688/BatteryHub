import { useId } from "react"

// The highlights on the metal edges also define the silhouette on dark surfaces.
const accent = "var(--accent-ink)"
const edge = "#b2b2b2"
const seam = "#1f1f1f"
const graphite = "#3b3b3b"

function instrument(kind: string, url: (name: string) => string) {
  const silver = url("silver"),
    rubber = url("rubber"),
    satin = url("satin"),
    chrome = url("chrome")
  switch (kind) {
    case "mouse":
      return (
        <g transform="rotate(24 34 32)">
          <path
            fill={rubber}
            stroke={edge}
            strokeWidth=".75"
            d="M17 31C17 15 21 5 34 5s19 10 19 28c0 17-5 26-18 26C21 59 17 48 17 31Z"
          />
          <path fill={graphite} d="M48 20c4 13 5 33-12 37 7-4 8-11 9-18Z" />
          <path
            fill={silver}
            stroke="#f7f7f7"
            strokeWidth=".6"
            d="M33 5C20 5 16 15 16 31c0 14 5 23 16 23s17-10 17-23C49 15 45 5 33 5Z"
          />
          <path fill="none" stroke="#6f6f6f" strokeWidth=".85" d="M32.5 5v20M16.5 28c5-1 11-3 16-3s11 2 16 3" />
          <rect x="29" y="9" width="7" height="15" rx="3.5" fill={seam} />
          <rect x="30" y="10" width="5" height="11" rx="2.5" fill={satin} />
          {[12, 14, 16, 18].map((y) => (
            <path key={y} stroke={seam} strokeWidth=".8" d={`M30 ${y}h5`} />
          ))}
          <path d="M31 29h3" stroke={accent} strokeWidth="1.65" strokeLinecap="round" />
          <path d="M19 29c-1 12 3 20 10 22" fill="none" stroke="white" strokeOpacity=".6" />
          <path d="M48 31v4m-.5 2-.75 3" stroke={seam} strokeWidth="1.5" strokeLinecap="round" />
        </g>
      )
    case "keyboard":
      return (
        <g transform="translate(34 32) scale(.93) rotate(-15) skewX(12) translate(-30 -14)">
          <rect x=".5" y="3" width="59" height="26" rx="3.5" fill={rubber} stroke={edge} strokeWidth=".8" />
          <rect x=".5" y=".5" width="59" height="25" rx="3" fill={satin} stroke={edge} strokeWidth=".7" />
          <rect x="2" y="2" width="56" height="22" rx="1.75" fill={seam} />
          {[
            [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
            [1.25, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1.75],
            [1.5, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1.5],
            [1.9, 1, 1, 1, 1, 1, 1, 1, 1, 2.1],
            [1.25, 1.25, 1, 4.5, 1, 1, 1, 1],
          ].map((widths, row) => {
            let x = 2.55
            return (
              <g key={row} transform={`translate(0 ${2.4 + row * 4.25})`}>
                {widths.map((units, col) => {
                  const start = x
                  x += units * 4.62
                  return (
                    <rect
                      key={col}
                      x={start}
                      width={units * 4.62 - 0.78}
                      height="3.48"
                      rx=".77"
                      fill={!row && !col ? accent : units > 1 || row === 0 ? satin : silver}
                      stroke="#ffffff"
                      strokeOpacity=".27"
                      strokeWidth=".33"
                    />
                  )
                })}
              </g>
            )
          })}
          <path d="M4 26h51" stroke="white" opacity=".24" strokeWidth=".6" />
        </g>
      )
    case "headset":
      return (
        <g transform="rotate(-15 34 32)">
          <path d="M10 38C6 20 14 7 33 7s27 15 23 31" fill="none" stroke={edge} strokeWidth="7.5" />
          <path d="M10 38C6 20 14 7 33 7s27 15 23 31" fill="none" stroke={rubber} strokeWidth="6" />
          <path d="M13 19C18 8 41 4 51 18" stroke={satin} strokeWidth="4.8" strokeLinecap="round" fill="none" />
          <path d="M9 25v9m48-10v9" stroke={chrome} strokeWidth="4" strokeLinecap="round" />
          <g transform="rotate(-11 17 43)">
            <rect x="7" y="30" width="18" height="26" rx="8.5" fill={chrome} stroke={edge} strokeWidth=".7" />
            <ellipse cx="21" cy="43" rx="9" ry="14" fill={rubber} stroke="#818181" strokeWidth=".7" />
            <ellipse cx="23" cy="43" rx="4.4" ry="9" fill={seam} stroke={graphite} />
          </g>
          <g transform="rotate(10 48 43)">
            <rect x="35" y="28" width="20" height="29" rx="9" fill={rubber} stroke={edge} strokeWidth=".65" />
            <rect x="42" y="29" width="18" height="27" rx="9" fill={chrome} stroke={edge} strokeWidth=".6" />
            <rect x="44" y="30" width="15" height="24" rx="7.5" fill={satin} />
            <rect x="46" y="32" width="11" height="20" rx="5.5" fill={rubber} stroke={graphite} />
            <path d="M50 48h3" stroke={accent} strokeWidth="1.35" strokeLinecap="round" />
          </g>
        </g>
      )
    case "gamepad":
      return (
        <g transform="rotate(-12 34 32)">
          <rect x="13" y="11" width="14" height="9" rx="4" fill={rubber} stroke={edge} />
          <rect x="41" y="11" width="14" height="9" rx="4" fill={rubber} stroke={edge} />
          <path
            d="M5 44C7 25 11 14 20 14h28c10 0 14 19 15 31 1 12-6 14-13 5l-6-9H24l-7 10C11 59 3 55 5 44Z"
            fill={rubber}
            stroke={edge}
            strokeWidth=".8"
          />
          <path
            d="M5 43C8 21 12 13 21 14q13 2 26 0c9-1 13 10 16 29 1 10-5 12-11 4l-6-9H22l-6 9C10 55 4 53 5 43Z"
            fill={silver}
            stroke="#f9f9f9"
            strokeWidth=".8"
          />
          <path d="M22 30q12 4 24 0l-1 9H23Z" fill={graphite} />
          {[25, 43].map((x) => (
            <g key={x}>
              <circle cx={x} cy="36" r="6.6" fill={rubber} />
              <circle cx={x} cy="35" r="4.9" fill={satin} stroke="#141414" strokeWidth=".75" />
              <circle cx={x} cy="35" r="3.6" fill={rubber} />
            </g>
          ))}
          <path d="M17 18h4v4h4v4h-4v4h-4v-4h-4v-4h4Z" fill={rubber} stroke={seam} strokeLinejoin="round" />
          {[
            [49, 19],
            [44, 24],
            [54, 24],
            [49, 29],
          ].map(([x, y]) => (
            <circle
              key={x + y * 100}
              cx={x}
              cy={y}
              r="2.2"
              fill={y === 19 ? accent : satin}
              stroke={seam}
              strokeWidth=".8"
            />
          ))}
          <rect x="28" y="17" rx="2" width="12" height="7" fill={satin} />
          <circle cx="34" cy="27.5" r="1.8" fill={seam} />
        </g>
      )
    case "microphone":
      return (
        <g transform="rotate(17 34 32)">
          <rect x="32" y="20" width="18" height="32" rx="5" fill={chrome} stroke={edge} />
          <rect x="33" y="22" width="15" height="27" rx="4" fill={rubber} />
          <rect x="19" y="16" width="28" height="41" rx="6" fill={rubber} stroke={edge} strokeWidth="1" />
          <rect x="18" y="16" width="25" height="40" rx="5.5" fill={satin} stroke={edge} strokeWidth=".7" />
          <rect x="19.5" y="17" width="22" height="37.5" rx="4.7" fill={rubber} />
          <rect x="24" y="10" width="14" height="10" rx="3" fill={chrome} />
          <rect x="22" y="4" width="18" height="13" rx="6" fill={satin} stroke={edge} strokeWidth=".6" />
          <rect x="22" y="4" width="18" height="13" rx="6" fill={url("mesh")} />
          <circle cx="30.5" cy="33" r="7" fill={chrome} />
          <circle cx="30.5" cy="33" r="6" fill={rubber} />
          <circle cx="30.5" cy="33" r="4" fill={satin} />
          <path d="M29 46h3" stroke={accent} strokeWidth="2" strokeLinecap="round" />
          <path d="M45 27v5" stroke={edge} strokeWidth="1.4" strokeLinecap="round" />
        </g>
      )
    default:
      return null
  }
}

export function DeviceArt({ kind }: { kind: string }) {
  const id = useId().replace(/:/g, "")
  const art = instrument(kind, (name) => `url(#${id}-${name})`)
  if (!art) return null
  const materials = {
    silver: ["#fefefe", "#e3e3e3", "#c5c5c5", "#979797"],
    chrome: ["#929292", "#f2f2f2", "#7d7d7d", "#cccccc"],
    rubber: ["#5c5c5c", "#373737", "#232323", "#121212"],
    satin: ["#a4a4a4", "#6a6a6a", "#494949", "#363636"],
  }
  return (
    <svg width="100%" height="100%" viewBox="0 0 68 64" aria-hidden="true" focusable="false">
      <defs>
        {Object.entries(materials).map(([name, stops]) => (
          <linearGradient key={name} id={id + "-" + name} x1="12%" x2="87%" y1="0%" y2="100%">
            {stops.map((stopColor, i) => (
              <stop key={stopColor} offset={i / 3} stopColor={stopColor} />
            ))}
          </linearGradient>
        ))}
        <pattern id={id + "-mesh"} width="2.35" height="2.35" patternUnits="userSpaceOnUse">
          <circle cx="1.2" cy="1.2" r=".82" fill="#121212" />
        </pattern>
      </defs>
      {art}
    </svg>
  )
}
