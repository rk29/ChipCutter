@cam @threading
Feature: Helical Thread Milling
  As a CNC Machinist
  I want helical thread milling to enter and exit smoothly with centerline feed compensation and reject invalid thread configurations
  So that internal threads cut cleanly at the right pitch and chipload without crashing the thread mill

  Scenario: Helical thread milling generates smooth tangential helical entry and exit passes with centerline feed compensation
    Given a setup with a pre-drilled pilot hole configured for internal helical thread milling with centerline feed compensation
    When I generate toolpaths for the setup
    Then the thread milling toolpath enters and exits tangentially with helical arcs at the configured thread pitch
    And the cutting pass feedrate is scaled by the centerline-to-major-diameter compensation ratio

  Scenario: Configuring a thread mill with a pitch mismatch or insufficient pilot-hole clearance fails with a clear error
    Given a setup with thread milling operations that have a multi-form pitch mismatch or insufficient pilot-hole clearance
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails for both thread milling operations with clear geometry errors
