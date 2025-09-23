# Valhalla Exchange Technical discussion

This document outlines a technical discussion on a project that I did in the past that was challanging.

Note: I have strict NDA with Kraken. It's hard to explain how strict it is if you haven't already worked at Kraken so there is very little that I can share in terms of previous projects.
Before that I was at Jimdo, and while some interesting things were done there they're mostly related to the platform and do not reflect good software engineering habits. So I decided not to include that.
At Enfore, I worked on a very cool project that sounds a bit lame at first glance but is very useful and requires a lot of sitting down and building things the hard way. So I shared that instead. Unfortunately, this does mean that my memory is not 100% on this since this was a while ago.

## Project Context

Enfore AG was company that provided both web-shops (similar to Shopify/Stripe) as well as payment terminals and cash registers at shops across Germany.

Because Enfore wanted to wanted their payment processing system to be very responsive, they used CQRS and event sourcing to build a rather complicated internal protocol on which every application worked.
Aside from being async and very complicated, it had issues such as schemas reusing variables to indicate different things in different scenarios leading to huge cyclometric complexity.

Enfore decided to start selling their product and services to larger and larger businesses. Many of these businesses had their ERP systems in place and wanted to integrate the product with their existing systems.

Enfore decided to build an app-store where third party vendors could come in and build integration with their product and other products (example: Enfore SAP sync built by a third-party developer).

Building this app store requires a few things: an API that the app vendors could integrate with, multi-tenancy system for authentication and authorization that did not exist, and porting several hundreds of APIs that were extremely brittle. Enfore quickly realised that it's simply not sustainable to write REST APIs on top of existing event sourced system because developers would keep missing key bits and introducing new bugs that would often lead to serious outcomes.

## Project Summary

Given that most of issues at Enfore are caused by human error during development, come up with a framework that could be used across company to build both internal products and APIs that were focused on reducing human error. Senior engineers would work on this and the company could hire many juniors to use this framework to keep building things at scale.

This would require the following:
1. A framework for taking the API specification agreed upon between Enfore and a customer and allow junior developers to write business logic to hook into this without having to worry about validation, type refinements, and how it actually integrates with the async APIs
2. A fresh authentication and authorization system with multi tenancy. In summary, this would just lead to OAuth 2.0.
3. A way to integrate the code created during business logic to integrate with existing async APIs and build new ones too.
4. Deploy the whole thing with CI+CD since everything before this was a monolith managed with scripts and prayers.

## My Role

I was a mid-level engineer at the time and asked to come in and do some research into the existing systems. I did that for a week and even built an API as an example of what we want APIs we serve to external clients to look like.
I then proposed the following things:

1. Either define APIs in a Scala (that's what the company used) and generate API specs and docs from it, or do it the other way around. It was insanely common for the two to drift at Enfore and basically no way to converge them once they had drifted. This would enforce good habits.
	1. This was followed up with modifications to the existing tooling to help help developers implement changes to business logic if the spec changed.
	2. Tooling for verifying backwards compatibility since we're shipping this to other companies after all.
2. A consultation with our operations team lead to us deciding to just host everything on Kubernetes that they had already provisioned. Nobody knew how to use Kubernetes at this point aside from ops team other than me because I'd been a platform engineer in the past anyway.
3. OAuth 2.0, obviously. Let's not reinvent the wheel here.
4. CI+CD, we do as things move.

I was quickly assigned as a lead to this project. We had 7 engineers at the height of the project, 2 at the lowest, and 5 on average.
I worked on this whole thing, including building new APIs, for two years and loved every bit of it.

## Challenges

1. Very few people knew who the async APIs worked. This required sitting down with loads of people and asking them loads of questions.
2. OpenAPI 3.0 spec is pretty nice. But anyone with experience in FP would hate it because it doesn't map very well to ADTs and even worse — Scala doesn't always map very well to ADTs (it does not, but back then it didn't).
	1. This would take the most amount of time but this would also yield to amazing results in the end.
3. Obviously, you cannot build the whole thing in one go. Making it iterative and incremental is the way to go. But if you're constantly changing code-gen then you also need to update the code that changes how that generated code is used.

## What we built

- A highly opinionated OpenAPI 3.0 -> Scala codegen with 3 pieces: (1) an SBT plugin to aggregated/resolve the spec, (2) a generator that parses to an internal AST/IR and prints out code, and (3) a companion library that glues it all together.
- An OAuth 2.0 based system with a UI.
- A CLI tool (this was written in Python just for fun) that would upgrade the code that used the generated libraries every time we changed the codegen bit.
- A tool with a suite of tests we call diagnostics tests that is use for diagnosing things when something went wrong. These tests run against the production environment to verify correctness and functionality.
- A notifications system for delivering async notifications via webhooks to clients who would subscribe to these notifications. The notifications would be based on the events from the event sourced system.
