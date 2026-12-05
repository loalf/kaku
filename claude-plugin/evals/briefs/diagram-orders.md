Can you draw an architecture diagram of our order pipeline? I want to put it in the engineering onboarding doc.

How it works today:

- Customers order from the web app or the mobile app. Both call the API gateway.
- The gateway routes to the Orders service, which writes to a Postgres database and publishes an event to the Kafka topic `order-events`.
- Three things consume `order-events`: the Payments service (which calls Stripe), the Inventory service (which has its own Redis cache), and an Email worker that sends confirmations through Postmark.

Show synchronous calls as solid arrows and asynchronous ones (anything through Kafka) as dashed arrows, with a small legend that says which is which. Stripe and Postmark are third parties, so make them look different from our own services.

Save the drawing as `order-pipeline.kaku`.
