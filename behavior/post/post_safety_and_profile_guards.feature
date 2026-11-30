@post @safety @gcode
Feature: Post-Processor Safety and Built-In Profile Guards
  As a CNC Machinist
  I want built-in post-processor profiles to stay read-only and G-code posting and command-line builds to reject unsafe inputs or simulated crashes
  So that corrupted profiles, empty jobs, or unverified crashes never reach my CNC machine

  Scenario: Built-in post-processor profiles reject direct modification or deletion while cloning to a custom profile succeeds
    Given a built-in read-only post-processor profile
    When I attempt to modify or delete the built-in post-processor profile and then clone it to a custom profile
    Then direct modification and deletion of the built-in post-processor profile are rejected while the cloned custom profile saves, reloads, and deletes cleanly

  @ignore
  Scenario: G-code posting rejects an empty setup or unsafe injected control characters with a clear error
    Given a setup with no enabled operations and a custom post-processor profile containing unsafe injected control characters
    When I attempt to post G-code for both unsafe setups
    Then G-code posting rejects the empty setup and rejects the unsafe injected control characters with clear errors

  Scenario: Command-line build blocks G-code export when pre-post stock simulation detects a critical crash
    Given a saved project on disk whose generated setup causes a critical crash in stock simulation
    When I run command-line build for the project
    Then the command-line build fails and writes no G-code files to the output directory
