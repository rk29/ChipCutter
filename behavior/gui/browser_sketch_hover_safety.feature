@gui @browser @usability
Feature: Project Browser Sketch Visibility Hover Safety
  As a CNC Machinist
  I want a sketch's visibility icon in the Project Browser to stay stationary when hovered and never swap places with the delete control
  So that I cannot accidentally delete a sketch while toggling its visibility

  Scenario: Hovering over a sketch visibility icon keeps it stationary and prevents Delete from appearing under the cursor
    Given an open project with a sketch in the Project Browser
    When I hover over the sketch visibility control in the Project Browser
    Then the sketch hover controls remain stationary with Delete positioned strictly to the left
    And clicking the sketch visibility control toggles state without deleting the item
