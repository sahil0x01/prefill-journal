/** Everything on this page that is particular to Journal. */
export const PRODUCT: {
  name: string;
  repo: string;
  devAppUrl: string;
  headline: string;
  lead: string;
  underButtons: string;
  tour: { title: string; text: string };
  features: { title: string; items: { title: string; text: string }[] };
  steps: string[];
  example: string;
  closing: string;
  faq: string[][];
} = {
  "name": "Journal",
  "repo": "https://github.com/sahil0x01/prefill-journal",
  "devAppUrl": "http://localhost:5182",
  "headline": "A journal only you can read.",
  "lead": "One page a day, encrypted in your browser before it's saved. Open source, and free to self-host.",
  "underButtons": "Free up to 100 MB. Uses your prefill account, so Notes and Tasks open with it too.",
  "tour": {
    "title": "A day in Journal.",
    "text": "Writing today's page, drawing on it, adding a photo, and finding an old day again."
  },
  "features": {
    "title": "Write, draw and look back.",
    "items": [
      {
        "title": "A page a day",
        "text": "Lined, dotted, grid or blank paper, and five pens. Today's page is what opens."
      },
      {
        "title": "Drawings and attachments",
        "text": "Draw on the page with a mouse or stylus, and add photos, video, sound and files."
      },
      {
        "title": "Find any day",
        "text": "A calendar, search across every page, and what you wrote on this day in past years."
      }
    ]
  },
  "steps": [
    "Your password makes the key, in your browser.",
    "Pages and files are encrypted before they're uploaded.",
    "The server only ever gets the encrypted copy."
  ],
  "example": "Walked home the long way. The jacarandas have started, and I finally called Dad.",
  "closing": "Start writing in private",
  "faq": [
    [
      "Can you read my journal?",
      "No. Your prefill password makes the key in your browser, and it is never sent to us."
    ],
    [
      "Do I need a separate account for each app?",
      "No. One prefill account works in Notes, Journal and Tasks."
    ],
    [
      "What if I forget my password?",
      "Use the recovery key you get at signup. Lose both and your pages can't be decrypted."
    ],
    [
      "Can I take my writing with me?",
      "Yes. Export everything as Markdown, one file per day, with your photos, files and drawings."
    ],
    [
      "What does it cost?",
      "Hosted prefill is free for up to 100 MB, with every feature included. The paid prefill plan gives 100 GB for $5 a month or $50 a year. One plan covers every prefill app, and you manage it from the account page in any of them."
    ]
  ]
};
