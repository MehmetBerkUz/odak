/** @type {import('tailwindcss').Config} */
module.exports = {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    extend: {
      colors: {
        odak: {
          ink: '#0f172a',
          panel: '#f8fafc',
          accent: '#1d4ed8',
          accentSoft: '#dbeafe',
          border: '#e2e8f0',
        },
      },
    },
  },
  plugins: [],
};
