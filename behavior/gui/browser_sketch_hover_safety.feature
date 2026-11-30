@gui @browser @usability
Feature: Project Browser Sketch Visibility Hover Safety
  As a CNC Machinist
  I want a sketch's visibility icon in the Project Browser to stay stationary when hovered and never swap places with the delete control
  So that I cannot accidentally delete a sketch while toggling its visibility

  Scenario: Hovering over a sketch visibility icon keeps it stationary and prevents Delete from appearing under the cursor
    Given an open project containing a sketch in the Project Browser
    When I move the pointer directly over the sketch row's visibility icon
    Then the visibility icon remains at the exact same horizontal screen position as when the row was not hovered
    And the hover-only delete control does not overlap the unhovered visibility icon's position
    And clicking at that position toggles the sketch's visibility without deleting the sketch
