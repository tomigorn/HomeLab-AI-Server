# Prompting guides

One file per model and task: `<model>.<task>.md` (named in `models.json`, key `guide`). `review.md` is the checklist the reviewer (🔁 Improve, automatic review rounds) uses for every model.

They are written for the chat AI, in English. Edit them freely, then load them without switching models:

```sh
sudo ai-image-model refresh
```

The guide of the model in use goes into the system prompt of the image presets (🎨 Image, 🎨 Image ⚠️ UNCENSORED) and to the reviewer; `review.md` goes only to the reviewer.
