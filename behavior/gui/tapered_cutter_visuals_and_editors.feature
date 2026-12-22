@gui @inspector
Feature: Canonical 2D and 3D Tapered Cutter Visuals, Tool Library, and Backplot Inspector Controls
  As a CNC Machinist
  I want the Tool Library, Project Tool Inspector, 3D viewport cutter preview, and Backplot Inspector to display and edit tapered ball-nose cutters and narrow engraving bits from one exact profile
  So that what I see in both the 2D schematic and 3D preview matches the real physical cutter and stays layout-stable

  @ignore
  Scenario: Authoring a tapered ball-nose cutter in the Tool Library displays taper controls and keeps layout stable
    Given an open desktop workspace
    And a variable "taper_deg" with an arbitrary value between 2.0 and 12.0
    When I create a tapered-ball-nose cutter with taper angle $taper_deg degrees in the Tool Library dialog
    Then the Tool Library dialog stays within 1 px drift across 10 frames
    And the Tool Library inspector displays taper angle $taper_deg degrees and a derived upper cutting diameter

  @ignore
  Scenario: Editing a narrow engraving cutter updates both 2D schematic and 3D preview to match the physical taper profile
    Given an open desktop workspace
    And a variable "angle_deg" with an arbitrary value between 15.0 and 45.0
    When I set the active engraving cutter included angle to $angle_deg degrees in the Tool Library dialog
    Then the 2D cutter schematic matches the configured cutter profile within 0.01 mm
    And the 3D viewport cutter mesh matches the configured cutter profile within 0.01 mm

  @ignore
  Scenario: Assigning a tapered ball-nose override in the Backplot Inspector preserves taper angle and keeps layout stable
    Given an open desktop workspace with a standalone G-code backplot session
    And a variable "taper_deg" with an arbitrary value between 3.0 and 10.0
    When I set the backplot tool override to tapered-ball-nose at $taper_deg degrees
    Then the Backplot Inspector displays a tapered-ball-nose tool override at $taper_deg degrees
    And the Backplot Inspector stays within 1 px drift across 10 frames
